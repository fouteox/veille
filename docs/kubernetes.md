# Kubernetes

```bash
helm install veille oci://ghcr.io/fouteox/charts/veille --namespace veille --create-namespace
kubectl exec --namespace veille deploy/veille -- veille url
kubectl port-forward --namespace veille service/veille 8345
```

The dashboard opens at the address printed by the second command. Veille runs once in the cluster, with a relay on each
node. There is no key to copy: Veille gives the relays their access itself.

Then add the package of your framework to the application ([Laravel](laravel.md), [Laravel for Go](laravel-go.md) or
[Laravel for Rust](laravel-rust.md)), and mount the folder of the relay in each `Deployment`, `Job` or `CronJob` that runs
it:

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

## Values

All of them are in [values.yaml](../charts/veille/values.yaml). The most useful ones:

| Value | What it sets |
|---|---|
| `settings` | The [settings](configuration.md) of Veille, such as `VEILLE_RETENTION_DAYS: "30"` |
| `envFrom` | Where to read those that are secrets, such as the password or the webhook of the alerts |
| `persistence` | Size and class of the volume. A local disk or a block volume, never NFS |
| `ingress` | A domain name for the dashboard, always with a certificate |
| `podSecurityContext`, `securityContext` | Account and [rights](#rights) of Veille |
| `relay.hostPath` | Folder of the socket on the nodes |

For example, to receive the alerts:

```bash
kubectl create secret generic veille-settings --namespace veille \
  --from-literal=VEILLE_ALERT_WEBHOOK=https://hooks.slack.com/services/...
helm upgrade veille oci://ghcr.io/fouteox/charts/veille --namespace veille --reset-then-reuse-values \
  --set 'envFrom[0].secretRef.name=veille-settings'
```

## Rights

Veille runs under an account without any right, and respects the `restricted` level of the
[Pod Security Standards](https://kubernetes.io/docs/concepts/security/pod-security-standards/). The relays do not: they
open a folder of their node, and start as root, the time to take it. A cluster that enforces these standards must allow
it in this namespace:

```bash
kubectl label namespace veille pod-security.kubernetes.io/enforce=privileged
```

If nobody can allow it, put [a relay in each pod](#a-relay-in-each-pod) instead.

## Several applications

Install Veille once for each application, in its own namespace, with `--set relay.hostPath=/run/veille-shop`. Mount this
folder on `/run/veille` in the pods of the application.

## Veille on another machine

With `--set relay.server=10.0.0.5`, the chart only installs the relays. Give them
[their settings](network.md#an-application-on-another-machine):

```bash
kubectl create secret generic veille-relay --namespace veille --from-env-file=relay.env
```

## A relay in each pod

When a relay is replaced, at each new version of Veille, the measures of its node are lost for about a second, and counted.
Some namespaces also forbid `hostPath`. In both cases, a relay can go with each pod instead. It starts before the application
and stops after it, under an account of its own and without any right. Set `relay.enabled` to `false`, then:

```yaml
spec:
  template:
    spec:
      initContainers:
        - name: veille
          image: ghcr.io/fouteox/veille
          restartPolicy: Always
          envFrom:
            - secretRef: {name: veille-relay} # From relay.env, in this namespace.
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
      volumes:
        - name: veille
          emptyDir: {} # On the disk: Veille refuses a volume in memory, open to all as /tmp is.
```

Give the secret to the namespace of the application, here `shop`. Inside the cluster, the address of Veille is
`veille.veille`: the service, then its namespace.

```bash
kubectl exec --namespace veille deploy/veille -- veille relay-env veille.veille > relay.env
kubectl create secret generic veille-relay --namespace shop --from-env-file=relay.env
```

## Keys chosen in advance

Veille creates its keys at its first start, and keeps them in its volume. When all the secrets of the cluster come from Git,
encrypted, choose them before:

```bash
cat > veille.env <<EOF
VEILLE_KEY=$(openssl rand -hex 32)
VEILLE_CA_KEY=$(openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -outform DER | openssl base64 -A)
EOF
docker run --rm --env-file veille.env ghcr.io/fouteox/veille relay-env veille.veille > relay.env
```

`veille.env` is the secret of Veille: name it in `envFrom`, with its password if you choose that too. `relay.env` is the one of
the relays of the pods. The relays of the nodes need nothing: Veille still gives them their access.

A relay only reads its access when it starts. After a change of these keys, restart Veille, then the relays:
`kubectl rollout restart --namespace veille deployment/veille daemonset/veille-relay`.
