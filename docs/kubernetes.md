# Run Zettel on Kubernetes

There is a Helm chart, and a container image that it uses. Both come from every push to `main`, after all tests have passed. The
chart is built on [the library behind bjw-s' app-template](https://bjw-s-labs.github.io/helm-charts/docs/app-template/),
so whoever knows that one knows this one: all its settings are there, under the same names.

You need:

- Kubernetes 1.31 or newer, `kubectl` and Helm 3.18 or newer.
- A Postgres 18 with a database for Zettel alone. The chart does not bring one.
- An Ingress controller or a Gateway with a certificate. For a first look you need neither.

The files that are named here are in this repository, and the commands are meant for its folder. They work in `bash` and in
`fish`. Everything goes into one namespace:

```sh
kubectl create namespace zettel
kubectl config set-context --current --namespace zettel
```

## 1. Whether you need an account

The image is `ghcr.io/zettelorg/zettel`, and the chart is `oci://ghcr.io/zettelorg/charts/zettel`. This says whether anybody can have them:

```sh
helm show chart oci://ghcr.io/zettelorg/charts/zettel --devel
```

If it shows the chart, go on with the next step. If it says `denied` or `unauthorized`, the packages are not public yet, and only people with access to
the repository get them. In that case:

1. Make a token on GitHub, under **Settings → Developer settings → Personal access tokens → Tokens (classic)**, with the one scope `read:packages`.
2. Give it to Helm and to Kubernetes, with your own name in the place of `ana`. The first command asks for the token, and the second passes it on
   without showing it. It passes on every registry that Helm knows:

   ```sh
   helm registry login ghcr.io --username ana
   kubectl create secret generic zettel-registry --type kubernetes.io/dockerconfigjson \
     --from-file .dockerconfigjson="$(helm env HELM_REGISTRY_CONFIG)"
   ```

3. Add this to the values in step 3:

   ```yaml
   defaultPodOptions:
     imagePullSecrets:
       - name: zettel-registry
   ```

4. For the [backups](#backups), and whatever else uses the image in this namespace:

   ```sh
   kubectl patch serviceaccount default --patch '{"imagePullSecrets": [{"name": "zettel-registry"}]}'
   ```

5. With [Flux](#with-flux), add `secretRef: { name: zettel-registry }` under `spec` of the `OCIRepository` of this chart.

Once they are public, none of this is needed, and you can take it away again.

## 2. Postgres

With [CloudNativePG](https://cloudnative-pg.io) in the cluster, this makes one:

```sh
kubectl apply --filename deploy/examples/postgres-cloudnative-pg.yaml
kubectl wait --for condition=Ready cluster/zettel-db --timeout 10m
```

That is three copies of the database, each on a machine of its own. What Zettel calls saved is on two of them, so the loss of one machine
loses nothing. The price is that every save waits for the second machine. While only one is left, nothing is saved until another one is
back, and what people type meanwhile stays in their browser. Zettel then has up to 49 connections open, and Postgres allows 100. A page that
somebody was just writing on opens again when the second machine is back. They can read then only if the one that is left was the one that writes: the
others do not take over alone, because nobody could say whether they have everything. It needs CloudNativePG 1.28 or newer.

**With fewer than three machines**, or if one copy and your backups are enough, change the file before you apply it: set `instances: 1`, and
take out `affinity` and `synchronous`.

Its memory is that of a small server. If you give it more, raise `shared_buffers` with it: [what makes Postgres faster](configuration.md#what-makes-postgres-faster).

It writes the address with the password into a Secret, `zettel-db-app`, under the key `uri`. The chart looks there by itself.

**Any other Postgres** works as well. Put its address into a Secret of the same name, and there is nothing to set:

```sh
kubectl create secret generic zettel-db-app --from-literal uri='postgres://zettel:password@db.example.org:5432/zettel'
```

With another name, set it under `DATABASE_URL` in your values, as in [values.yaml](../deploy/helm/zettel/values.yaml).

Zettel does not start with some addresses:

- **A pooler that shares sessions**, such as PgBouncer or a CloudNativePG `Pooler` with `transaction`. Connect to Postgres itself
  (`zettel-db-rw`), or use `session`.
- **An address that insists on TLS**, with `sslmode=require` or more. Zettel speaks to Postgres without encryption, so keep the way
  between them inside the cluster.

## 3. Install it

Write a file `my-values.yaml`. For a first look this is enough:

```yaml
controllers:
  zettel:
    containers:
      app:
        env:
          ZETTEL_PUBLIC_URL: http://localhost:8080
```

Then:

```sh
helm install zettel oci://ghcr.io/zettelorg/charts/zettel --devel --values my-values.yaml --wait --timeout 10m
```

`--devel` asks for the newest build of `main`. There is no release yet. Once there is one, leave it out.

Get the setup link:

```sh
kubectl logs deployment/zettel | grep "Set up Zettel" | tail -n 1
```

Whoever opens it first makes the first account and the first workspace, and is the admin of the server. Every start prints a new link until
somebody has, and only the last one works. To open it at `http://localhost:8080`, keep this running:

```sh
kubectl port-forward service/zettel 8080
```

### With its real address

`ZETTEL_PUBLIC_URL` has to be exactly what people have in the address bar: `https`, the name, and the port if there is one. Copy one of these
into your `my-values.yaml`, and put your own names in:

- [values-ingress.yaml](../deploy/examples/values-ingress.yaml), for an Ingress
- [values-gateway.yaml](../deploy/examples/values-gateway.yaml), for a Gateway (Gateway API)
- [values-authentik.yaml](../deploy/examples/values-authentik.yaml), for single sign-on in addition. [authentik.md](authentik.md) has the
  rest of it. Secrets are never in the values, only their names.

`ZETTEL_TRUSTED_PROXIES` has to name the addresses of the proxy, which are mostly the ones that the cluster gives to pods. This shows them for each
machine:

```sh
kubectl get nodes --output jsonpath='{.items[*].spec.podCIDR}{"\n"}'
```

Without it, all people look like one to Zettel, and somebody who guesses passwords locks everybody out for a while.

The proxy must let WebSockets through, and should have no limit for the size of a request or for its time.

Give Helm the file again, as in [Update](#update). [configuration.md](configuration.md) has every other setting.

## What the chart does

- **One server, never two.** `replicas` stays 1. A second one on the same database waits for half a minute and stops, so that nobody overwrites what
  another has typed. An update first stops the old one, and Zettel is away for some seconds. Open pages come back by themselves.
- **It may take an hour to start.** An update can change the whole database, and Kubernetes must not end it in the middle.
- **Restarts and the database.** Kubernetes restarts Zettel when it does not answer (`/api/health`), and not because Postgres is down. It goes on
  sending requests to it then, because there is no second Zettel that could take them. So the app can say what is wrong, and goes on by
  itself when the database is back. A Zettel that is "not ready" would only be hidden behind an error page of the proxy.
- **For your monitoring there is `/api/ready`.** It answers 503 while people cannot work because the database is away. Do not make it the
  readiness probe.
- **1 GiB of memory.** That is enough for a small team. The server finds out by itself what `resources.limits.memory` is, and stays below.
  With less than 640 MiB there is no [search by meaning](configuration.md#search-by-meaning), which is on otherwise.
- **No rights.** It is not root, has no token for the cluster, and can write to one place only: the volume for the search indexes.
- **The search indexes are in an `emptyDir`**, at `/var/cache/zettel`. The server makes them from the database, so they need no storage of their own and
  no backup. Every update begins with an empty one: see [below](#the-search-indexes).

### The search indexes

They are a copy of the words of all pages, in the form that a search needs. If they are gone, the server makes them again by itself. Until a page is in
there, a search does not find it by its text, and says that something may be missing. Everything else works meanwhile.

|                                          | 5,000 pages | 100,000 pages |
| ---------------------------------------- | ----------- | ------------- |
| Room on the disk                         | 15 MB       | 250 MB        |
| The same while an admin has it made anew | 30 MB       | 500 MB        |
| Time until every page is there           | 1 second    | half a minute |

These are pages without comments. One with comments is in there twice, with them and without, because whoever may not see comments
must not find anything by them. So if people comment on every page, all of it is up to twice as much.

Every update begins with an empty volume, and half a minute is not worth storage that somebody has to look after. So the chart takes an `emptyDir`. It
is a matter of minutes with 500,000 pages (1.2 GB), or with a slow Postgres. Put a claim in its place then, and the server only reads what has changed
while it was away:

```yaml
persistence:
  search-index:
    type: persistentVolumeClaim
    accessMode: ReadWriteOnce
    size: 2Gi
```

The folder must belong to the user of the server (65532), or to root with the group of the server allowed to write, which `fsGroup` does. If the server
cannot use it, it says so once at the start (`the search indexes live in memory`), and goes on without it. They then take as much memory as the table says
for the disk, on top of everything else, so raise `resources.limits.memory` in that case.

## Update

```sh
helm upgrade zettel oci://ghcr.io/zettelorg/charts/zettel --devel --values my-values.yaml --wait --timeout 1h
```

Make a backup first: an update can change the database, and an older Zettel does not start with a newer one. If nothing has changed there, this
goes back:

```sh
helm rollback zettel --wait
```

Every chart has the one image in it that was tested, by its digest. So the version of the chart decides everything, and
`helm list` shows it. To choose a version, add `--version 0.1.0-main.57` instead of `--devel`.

## Backups

Everything is in the database, files too, and [backup.md](backup.md#what-is-in-it) says what that means. The chart makes no backups. There are two good
ways, and one of them is enough.

**CloudNativePG** can write its whole log to an object store, and go back to any minute:
[its documentation](https://cloudnative-pg.io/documentation/current/backup/) says how. If your sign-in provider is asked about people again, read
[what that means after going back](backup.md#people-who-are-gone), and give a Zettel on a second cluster beside the real one no `ZETTEL_SECRET_KEY` and no `ZETTEL_SECRET_KEY_BEFORE`.

**Or a file every night.** This makes one at a quarter past three, reads it back, and keeps the newest 14, in a volume of its own. The files are the same as
those of `scripts/backup.sh`, so they also go from Docker to Kubernetes and back:

```sh
kubectl create configmap zettel-backup --from-file scripts/backup-lib.sh --dry-run=client --output yaml | kubectl apply --filename -
sed "s|ZETTEL_IMAGE|$(kubectl get deployment zettel --output jsonpath='{.spec.template.spec.containers[0].image}')|" deploy/examples/backup-cronjob.yaml | kubectl apply --filename -
```

**Do this again after each update of Zettel**, because every night Zettel itself looks whether everything in the database is whole. If not, the Job fails: it
has made its backup all the same, and deletes no old one. `kubectl get jobs` shows that, and
`kubectl logs job/<its name> --all-containers --ignore-errors` says what is damaged.
[backup.md](backup.md#is-everything-whole) says what to do then.

Make one now, and look at what it says. By hand it deletes no old one either:

```sh
kubectl create job zettel-backup-now --from cronjob/zettel-backup && \
  kubectl wait --for condition=Complete job/zettel-backup-now --timeout 30m && \
  kubectl logs job/zettel-backup-now --all-containers && \
  kubectl delete job zettel-backup-now
```

The volume is in the same cluster. Copy the files to another place as well. They are not encrypted.

### Put a backup back

Stop Zettel:

```sh
kubectl scale deployment zettel --replicas 0
kubectl wait --for delete pod --selector app.kubernetes.io/name=zettel --timeout 1m
```

This puts `zettel-2026-12-26-031500.dump` in the place of everything that is there now. For another one, write its date in all four places:

```sh
sed -e "s|ZETTEL_DATE|2026-12-26-031500|" -e "s|ZETTEL_IMAGE|$(kubectl get deployment zettel --output jsonpath='{.spec.template.spec.containers[0].image}')|" deploy/examples/restore-job.yaml | kubectl create --filename - && \
  kubectl wait --for condition=Complete job/zettel-restore-2026-12-26-031500 --timeout 1h && \
  kubectl logs job/zettel-restore-2026-12-26-031500 --all-containers && \
  kubectl delete job zettel-restore-2026-12-26-031500
```

At the end it says which backup is in its place. If two of these run at once, one of them changes nothing and says so: the one that is done last, or the one that finds the other at work. Only then start Zettel again:

```sh
kubectl scale deployment zettel --replicas 1
```

It needs as much room in the database again as Zettel takes. What a run has left that failed is deleted by one that
comes a day later, and named by one that comes sooner. If it fails or is stopped, the old Zettel is in its place, and nothing has changed. This says why:

```sh
kubectl get pods
kubectl logs job/zettel-restore-2026-12-26-031500 --all-containers --ignore-errors
```

Before you try the same backup once more, delete its Job.

What was there before is kept in the same database, as a schema called `zettel_before_` and the time. The Job says how to delete it, and with CloudNativePG this
does it, in the instance that writes at the moment:

```sh
kubectl exec "$(kubectl get cluster zettel-db --output jsonpath='{.status.currentPrimary}')" --container postgres -- psql --dbname zettel --command 'DROP SCHEMA zettel_before_20261226_150700 CASCADE'
```

To go back to it instead, stop Zettel, and give both their other names:

```sh
kubectl exec "$(kubectl get cluster zettel-db --output jsonpath='{.status.currentPrimary}')" --container postgres -- psql --dbname zettel --single-transaction --command 'ALTER SCHEMA public RENAME TO zettel_not_wanted' --command 'ALTER SCHEMA zettel_before_20261226_150700 RENAME TO public'
```

What people see who had a page open is [the same as with Docker](backup.md#people-who-had-a-page-open).

## With Flux

- [flux-chart.yaml](../deploy/examples/flux-chart.yaml): this chart.
- [flux-app-template.yaml](../deploy/examples/flux-app-template.yaml): app-template itself, with the same settings. New defaults of this chart do not come by
  themselves then.

Both need the Secret with the address of the database. Flux would start Zettel again while you put a backup back, so stop it first with
`flux suspend helmrelease zettel`.

## If it does not start

```sh
kubectl get pods
kubectl describe pod --selector app.kubernetes.io/name=zettel
kubectl logs deployment/zettel --tail 20
```

| It says                                                          | which means                                                                                                                                        |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ZETTEL_PUBLIC_URL is missing` (Helm)                            | The address is not in your values.                                                                                                                 |
| `ErrImagePull`, `ImagePullBackOff`                               | The image is not public yet: [step 1](#1-whether-you-need-an-account). Or there is no way to `ghcr.io`.                                            |
| `CreateContainerConfigError`, `secret "zettel-db-app" not found` | There is no Secret with the address of the database.                                                                                               |
| `DATABASE_URL does not lead to Postgres itself`                  | There is a pooler in between that shares sessions.                                                                                                 |
| `ZETTEL_PUBLIC_URL must be set`                                  | The same, without the chart.                                                                                                                       |
| `asks for TLS`                                                   | The address of the database has `sslmode=require` or more. Zettel cannot do that yet.                                                              |
| `nothing answers at`                                             | Postgres does not run there, or a NetworkPolicy is in between.                                                                                     |
| `the search indexes live in memory`                              | It started, but cannot write to `ZETTEL_CACHE_DIR`. The end of the line says why.                                                                  |
| `ZETTEL_MEANING is on, and`                                      | It started, and search finds words only: there is no model, or too little memory. The end of the line says which.                                  |
| `there is no search by meaning`                                  | The same, where nobody has set `ZETTEL_MEANING`. Give it 640 MiB, or set it to `off`.                                                              |
| `another Zettel server is running on this database`              | Another one is still there, or a restore is bringing a backup up to date. After the loss of a machine it can take a moment until Postgres notices. |
| `previously applied but is missing`                              | A newer Zettel has changed the database. Update, or put a backup back.                                                                             |

## Remove it

```sh
helm uninstall zettel
```

The database and the backups stay. **These delete all notes and files for good:**

```sh
kubectl delete --filename deploy/examples/postgres-cloudnative-pg.yaml
kubectl delete --filename deploy/examples/backup-cronjob.yaml
```
