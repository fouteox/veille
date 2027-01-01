<!-- Translated from docs/kubernetes.md, git blob 56cc94922e613ce4e9975f4b91958f957937169f -->

# Kubernetes

Il vous faut [Helm](https://helm.sh) et `kubectl`, reliés à votre cluster. Sur un serveur k3s, lancez d'abord
`export KUBECONFIG=/etc/rancher/k3s/k3s.yaml` en root.

```bash
helm install veille oci://ghcr.io/fouteox/charts/veille --namespace veille --create-namespace --wait
kubectl exec --namespace veille deploy/veille -- veille url
kubectl port-forward --namespace veille service/veille 8345
```

Le tableau de bord s'ouvre à l'adresse affichée par la deuxième commande. Cette adresse contient l'utilisateur, `veille`,
et le mot de passe : le navigateur les demande si vous passez par un nom de domaine.

Si la première commande se termine par `context deadline exceeded`, lisez
`kubectl logs --namespace veille deployment/veille` : un réglage faux y est nommé.

Veille tourne une seule fois dans le cluster. Sur chaque nœud, un relais reçoit les événements de vos pods par une socket
et les transmet à Veille, qui donne elle-même leur clé à ces relais.

Ajoutez ensuite à l'application le paquet de votre framework : [Laravel for PHP](laravel.md), [Laravel for
Go](laravel-go.md), [Laravel for Rust](laravel-rust.md) ou [Symfony](symfony.md). Dans chaque `Deployment`, `Job` ou
`CronJob` qui la lance, montez le dossier du relais :

```yaml
spec:
  template:
    spec:
      containers:
        - name: app # Gardez le reste de ce conteneur.
          volumeMounts:
            - {name: veille, mountPath: /run/veille}
      volumes:
        - name: veille
          hostPath: {path: /run/veille, type: DirectoryOrCreate}
```

Dans un `CronJob`, ce `template` se trouve sous `spec.jobTemplate.spec`.

Ouvrez une page de l'application : sa route apparaît dans le tableau de bord en quelques secondes. Sinon, vérifiez que
son pod monte `/run/veille`, puis lisez les journaux des relais, qui nomment les envois en échec :

```bash
kubectl logs --namespace veille --selector app.kubernetes.io/component=relay --prefix
```

## Clusters restreints

Veille respecte le niveau `restricted` des [Pod Security
Standards](https://kubernetes.io/docs/concepts/security/pod-security-standards/). Le relais de chaque nœud, non : il
démarre en root et partage un dossier du nœud avec vos pods. Les niveaux `baseline` et `restricted` interdisent ce
dossier, même dans l'espace de noms de l'application.

Si votre cluster impose l'un d'eux, ajoutez `--set relay.enabled=false` à la première commande, et mettez [un relais dans
chaque pod](#un-relais-dans-chaque-pod). Sans cette option, la commande attend les relais et échoue. Relancez-la alors
avec `helm upgrade --install` à la place de `helm install`.

## Valeurs

[values.yaml](../../charts/veille/values.yaml) les contient toutes. Les plus utiles :

| Valeur | Ce qu'elle règle |
|---|---|
| `settings` | Mot de passe de l'utilisateur `veille`, durée de conservation et alertes, comme dans [Configuration](configuration.md#veille). Mettez les nombres entre guillemets, `VEILLE_RETENTION_DAYS: "30"`, ou utilisez `--set-string`, où une virgule dans une valeur s'écrit `\,`. Le programme les reçoit tels quels : `$$` et `$(NOM)` n'ont pas de sens particulier |
| `envFrom` | Secrets qui contiennent ces réglages, comme le mot de passe ou le webhook. `VEILLE_KEY`, `VEILLE_CA_KEY` et `VEILLE_ASSISTANT_KEY` ne sont acceptés qu'ici |
| `persistence` | Taille et classe du volume, 10 Gio par défaut. Un disque local ou un volume en mode bloc, pas de NFS |
| `ingress` | Nom de domaine du tableau de bord. Remplissez aussi `ingress.tls`, sinon le mot de passe circule en clair |
| `resources`, `nodeSelector`, `tolerations`, `affinity` | Pour Veille, et sous `relay` pour les relais. Un nœud marqué d'un taint n'a pas de relais, sauf si vous réglez `relay.tolerations` |
| `podSecurityContext`, `securityContext` | Utilisateur et droits de Veille |
| `relay.hostPath` | Dossier de la socket sur les nœuds |

Par exemple, pour recevoir les alertes :

```bash
kubectl create secret generic veille-settings --namespace veille \
  --from-literal=VEILLE_ALERT_WEBHOOK=https://hooks.slack.com/services/...
helm upgrade veille oci://ghcr.io/fouteox/charts/veille --namespace veille --reset-then-reuse-values \
  --set 'envFrom[0].secretRef.name=veille-settings' \
  --set settings.VEILLE_PUBLIC_URL=https://veille.example.com
```

`--set` remplace toute la liste. Si `envFrom` nomme déjà un secret, comme celui de [vos
clés](#des-clés-choisies-davance), nommez les deux :
`--set 'envFrom[0].secretRef.name=veille-keys' --set 'envFrom[1].secretRef.name=veille-settings'`.

## Plusieurs applications

Elles peuvent [partager une installation de Veille](installation.md#plusieurs-applications) : montez le dossier du
relais dans les pods de chaque application, quel que soit son espace de noms.

Pour les séparer complètement, installez Veille une fois pour chacune, dans son propre espace de noms et avec un autre
dossier, par exemple `--set relay.hostPath=/run/veille-shop`. Montez ce dossier sur `/run/veille` dans les pods de cette
application.

## Veille sur une autre machine

Avec `relay.server`, le chart n'installe que les relais. Mettez d'abord [leurs
réglages](network.md#une-application-sur-une-autre-machine) dans un secret :

```bash
kubectl create namespace veille
kubectl create secret generic veille-relay --namespace veille --from-env-file=relay.env
helm install veille oci://ghcr.io/fouteox/charts/veille --namespace veille --wait --set relay.server=10.0.0.5
```

## Un relais dans chaque pod

À utiliser dans un [cluster restreint](#clusters-restreints), ou pour garder tous les événements pendant une mise à jour :
pendant le remplacement du relais d'un nœud, les événements qui lui sont envoyés sont perdus, et comptés dans le tableau
de bord. Un relais placé dans le pod démarre avant l'application et s'arrête après elle.

1. Installez Veille avec `--set relay.enabled=false`.

2. Donnez les réglages des relais à l'espace de noms de l'application, ici `shop`. `veille.veille` est le service de
   Veille, puis son espace de noms :

   ```bash
   (umask 077 && kubectl exec --namespace veille deploy/veille -- veille relay-env veille.veille > relay.env)
   kubectl create secret generic veille-relay --namespace shop --from-env-file=relay.env
   ```

3. Ajoutez le relais au pod, et montez son dossier dans le conteneur de l'application :

   ```yaml
   spec:
     template:
       spec:
         initContainers:
           - name: veille
             image: ghcr.io/fouteox/veille:<version> # La même que celle du chart.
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
           - name: app # Gardez le reste de ce conteneur.
             volumeMounts:
               - {name: veille, mountPath: /run/veille}
         volumes:
           - name: veille
             emptyDir: {} # Sans "medium: Memory", que Veille refuse.
   ```

## Des clés choisies d'avance

Veille crée ses clés à son premier démarrage et les garde dans son volume. Si vous gardez les secrets de votre cluster
chiffrés dans Git, générez les clés vous-même :

```bash
(
umask 077
cat > veille.env <<EOF
VEILLE_KEY=$(openssl rand -hex 32)
VEILLE_CA_KEY=$(openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -outform DER | openssl base64 -A)
EOF
docker run --rm --env-file veille.env ghcr.io/fouteox/veille relay-env veille.veille > relay.env
)
```

Ajoutez `VEILLE_PASSWORD` à `veille.env` si vous le choisissez aussi, et `VEILLE_ASSISTANT_KEY=$(openssl rand -hex 32)`
si des [assistants de code](assistants.md) peuvent lire Veille. `relay.env` ne sert qu'aux [relais dans les
pods](#un-relais-dans-chaque-pod). Créez un secret à partir de `veille.env` avant d'installer Veille :

```bash
kubectl create namespace veille
kubectl create secret generic veille-keys --namespace veille --from-env-file=veille.env
helm install veille oci://ghcr.io/fouteox/charts/veille --namespace veille --wait \
  --set 'envFrom[0].secretRef.name=veille-keys'
```

Un relais lit sa clé au démarrage. Après un changement de ces clés, redémarrez Veille, puis les relais des nœuds :

```bash
kubectl rollout restart --namespace veille deployment/veille
kubectl rollout status --namespace veille deployment/veille
kubectl rollout restart --namespace veille daemonset/veille-relay
```

Les relais placés dans les pods demandent un nouveau `relay.env` : supprimez leur secret, recréez-le, puis redémarrez
l'application.
