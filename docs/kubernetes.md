# Kubernetes

```bash
helm install veille oci://ghcr.io/fouteox/charts/veille --namespace veille --create-namespace --wait
kubectl exec --namespace veille deploy/veille -- veille url
kubectl port-forward --namespace veille service/veille 8345
```

The dashboard opens at the address printed by the second command. This address contains the user, `veille`, and the
password: the browser asks for them if you use a domain name.

Veille runs once in the cluster. On each node, a relay receives the events of your pods through a socket and passes them
to Veille. Veille gives these relays their key itself.

Then add the package for your framework to the application: [Laravel for PHP](laravel.md), [Laravel for
Go](laravel-go.md) or [Laravel for Rust](laravel-rust.md). In each `Deployment`, `Job` or `CronJob` that runs it, mount
the folder of the relay:

```yaml
spec:
  template:
    spec:
      containers:
        - name: app # Keep the rest of this container.
          volumeMounts:
            - {name: veille, mountPath: /run/veille}
      volumes:
        - name: veille
          hostPath: {path: /run/veille, type: DirectoryOrCreate}
```

Open a page of the application: its route appears in the dashboard within seconds. If not, read the log of the relay on
its node.

## Restricted clusters

Veille meets the `restricted` level of the [Pod Security
Standards](https://kubernetes.io/docs/concepts/security/pod-security-standards/). The relay on each node does not: it
starts as root and shares a folder of the node with your pods. The `baseline` and `restricted` levels forbid this
folder, even in the application's namespace.

If your cluster enforces one of them, add `--set relay.enabled=false` to the first command, and put [a relay in each
pod](#a-relay-in-each-pod). Without it, the command waits for the relays and fails. In that case, run it again with
`helm upgrade --install` instead of `helm install`.

## Values

[values.yaml](../charts/veille/values.yaml) has all of them. The most useful ones:

| Value | What it sets |
|---|---|
| `settings` | Password of the user `veille`, retention and alerts, as in [Configuration](configuration.md#veille). Quote numbers: `VEILLE_RETENTION_DAYS: "30"` |
| `envFrom` | Secrets that contain these settings, such as the password or the webhook |
| `persistence` | Size and class of the volume, 10 GiB by default. A local disk or a block volume, not NFS |
| `ingress` | Domain name of the dashboard. Fill `ingress.tls` too, or the password travels in clear text |
| `resources`, `nodeSelector`, `tolerations`, `affinity` | For Veille, and under `relay` for the relays. A tainted node gets no relay unless you set `relay.tolerations` |
| `podSecurityContext`, `securityContext` | User and permissions of Veille |
| `relay.hostPath` | Folder of the socket on the nodes |

For example, to receive alerts:

```bash
kubectl create secret generic veille-settings --namespace veille \
  --from-literal=VEILLE_ALERT_WEBHOOK=https://hooks.slack.com/services/...
helm upgrade veille oci://ghcr.io/fouteox/charts/veille --namespace veille --reset-then-reuse-values \
  --set 'envFrom[0].secretRef.name=veille-settings' \
  --set settings.VEILLE_PUBLIC_URL=https://veille.example.com
```

## Several applications

They can [share one Veille](installation.md#several-applications): mount the folder of the relay in the pods of each
application, whatever its namespace.

To separate them completely, install Veille once for each, in a namespace of its own and with another folder, such as
`--set relay.hostPath=/run/veille-shop`. Mount this folder on `/run/veille` in the pods of that application.

## Veille on another machine

With `--set relay.server=10.0.0.5`, the chart installs only the relays. Store [their
settings](network.md#an-application-on-another-machine) in a secret:

```bash
kubectl create secret generic veille-relay --namespace veille --from-env-file=relay.env
```

## A relay in each pod

Use it in a [restricted cluster](#restricted-clusters), or to keep every event during an update: while the relay of a
node is replaced, the events sent to it are lost, and counted in the dashboard. A relay in the pod starts before the
application and stops after it.

1. Install Veille with `--set relay.enabled=false`.

2. Give the settings of the relays to the namespace of the application, here `shop`. `veille.veille` is the service of
   Veille, then its namespace:

   ```bash
   kubectl exec --namespace veille deploy/veille -- veille relay-env veille.veille > relay.env
   kubectl create secret generic veille-relay --namespace shop --from-env-file=relay.env
   ```

3. Add the relay to the pod, and mount its folder in the container of the application:

   ```yaml
   spec:
     template:
       spec:
         initContainers:
           - name: veille
             image: ghcr.io/fouteox/veille:<version> # Same as the chart.
             restartPolicy: Always
             envFrom:
               - secretRef: {name: veille-relay}
             securityContext:
               runAsNonRoot: true
               runAsUser: 10001
               allowPrivilegeEscalation: false
               readOnlyRootFilesystem: true
               capabilities: {drop: [ALL]}
               seccompProfile: {type: RuntimeDefault}
             startupProbe:
               exec: {command: [veille, health]}
               periodSeconds: 1
             volumeMounts:
               - {name: veille, mountPath: /run/veille}
         containers:
           - name: app # Keep the rest of this container.
             volumeMounts:
               - {name: veille, mountPath: /run/veille}
         volumes:
           - name: veille
             emptyDir: {} # Not "medium: Memory", which Veille refuses.
   ```

## Keys chosen in advance

Veille creates its keys at its first start and keeps them in its volume. If you keep the secrets of your cluster
encrypted in Git, generate the keys yourself:

```bash
cat > veille.env <<EOF
VEILLE_KEY=$(openssl rand -hex 32)
VEILLE_CA_KEY=$(openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -outform DER | openssl base64 -A)
EOF
docker run --rm --env-file veille.env ghcr.io/fouteox/veille relay-env veille.veille > relay.env
```

Create a secret from `veille.env`, and name it in `envFrom`. Add `VEILLE_PASSWORD` if you choose it too, and
`VEILLE_ASSISTANT_KEY=$(openssl rand -hex 32)` if [coding assistants](assistants.md) may read Veille. `relay.env` is
only for [relays in pods](#a-relay-in-each-pod).

A relay reads its key when it starts. After a change of these keys, restart Veille, then the relays of the nodes:

```bash
kubectl rollout restart --namespace veille deployment/veille
kubectl rollout status --namespace veille deployment/veille
kubectl rollout restart --namespace veille daemonset/veille-relay
```

The relays in pods need a new `relay.env`.
