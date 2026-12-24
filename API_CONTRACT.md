# Contrat de l'API RustNVR v1

Base : `/api/v1`. Réponses JSON en `snake_case`, horodatages en millisecondes
Unix (UTC). Les types Rust sont dans
[crates/rustnvr-api/src/dto.rs](crates/rustnvr-api/src/dto.rs) et leur miroir
TypeScript dans [web/src/types/api.ts](web/src/types/api.ts) : les deux
doivent évoluer ensemble.

- [Règles générales](#règles-générales)
- [Routes implémentées](#routes-implémentées)
- [Routes prévues (non implémentées)](#routes-prévues-non-implémentées)

## Règles générales

**Authentification.** Comptes stockés dans la base (mot de passe haché avec
Argon2) et sessions par cookie `rustnvr_session` (`HttpOnly`,
`SameSite=Strict`, 30 jours, `Secure` derrière un proxy qui envoie
`X-Forwarded-Proto: https`). Toutes les routes `/api/` exigent une session ou
des identifiants HTTP Basic d'un compte (scripts), sauf `/auth/status`,
`/auth/login`, `/auth/setup` et `/languages…` (fichiers de traduction). Les fichiers de l'interface sont publics (ils
ne contiennent aucune donnée). Rôles : `admin` (tout) et `viewer` (lecture
seule : `GET`, plus sa déconnexion, son mot de passe, sa double
authentification, ses jetons, l'ouverture du
direct WebRTC `POST /cameras/{id}/live/webrtc` et le serveur MCP `POST /mcp`,
qui n'ouvre que ses outils de lecture ; sinon 403 ; l'interface grise
alors toutes les commandes de modification). Un lecteur ne lit pas non plus
les réglages (`GET /settings`, `/mqtt`, `/storage/destinations`,
`/devices/video`, `/audit`, comme déjà `/users`, `/webhooks` et `/logs` :
403) : l'interface ne lui montre ni les pages Caméras et Stockage, ni les
réglages. Il peut être limité à certaines caméras (`cameras` de son compte) :
les autres n'existent pas pour lui — 404 sur `/cameras/{id}…`,
`/recordings/{destination}/{caméra}/…` et `/ai/captures/{caméra}/…`, et
absentes de toutes les listes (`/cameras`, `/events`, `/events/stats`,
`/crossings`, `/protected`, `/ai/captures`, le détail par caméra de
`/storage`, les messages du WebSocket) ; un changement de ces droits
s'applique à la requête suivante, sans reconnexion ; les connexions déjà
ouvertes suivent sous 5 s (WebSocket d'état : nouvelle liste `cameras` ;
direct vidéo, MSE ou WebRTC, d'une caméra retirée : fermé, avec la raison
`access to this camera withdrawn`). Toute
requête qui modifie quelque chose et porte un en-tête `Origin` d'un autre site
est refusée (403). 5 échecs de connexion en 15 min, par adresse ou par compte,
bloquent les essais 15 min (429). Au démarrage, si la base n'a aucun compte et
que `web.username` / mot de passe sont configurés, ce compte est créé comme
administrateur. Sans compte ni `web.username`, l'accès est libre (et
l'interface propose de créer le premier administrateur) ; le serveur écoute
alors en `127.0.0.1` par défaut et refuse une autre adresse sauf
`web.allow_unauthenticated_remote = true`. Sans base de données, l'ancien mode
s'applique : HTTP Basic avec `web.username` sur toutes les routes. HTTPS
intégré (TLS 1.2/1.3, HTTP/2) avec `web.tls_cert` + `web.tls_key`, ou un
certificat auto-signé généré dans `<data_dir>/tls` (`web.tls_self_signed`) ;
les cookies sont alors `Secure` et le direct passe en `wss://`.

**Double authentification (TOTP).** Un compte peut ajouter à sa connexion le
code à 6 chiffres d'une application d'authentification (RFC 6238 : SHA-1, pas
de 30 s, le pas courant et ses deux voisins acceptés, chaque code une seule
fois), ou l'un de ses 10 codes de secours (`xxxx-xxxx`, un usage chacun).
`POST /auth/login` répond alors `401 totp_required` tant que `code` manque,
`401 bad_code` (compté comme un échec de connexion) s'il est faux ou déjà
utilisé. HTTP Basic avec le mot de passe est refusé pour ce compte (401) :
un script passe par un jeton. `rustnvr reset-password` désactive aussi la
double authentification du compte (téléphone perdu).

**Jetons d'API.** Un jeton (`rnvr_` suivi de 43 caractères) se connecte
comme son compte : en-tête `Authorization: Bearer rnvr_…`, ou comme mot de
passe de HTTP Basic avec le nom du compte. Seul son SHA-256 est gardé ; sa
dernière utilisation est notée (à la minute près). Un jeton en lecture seule
ne modifie rien (403, comme un lecteur), même pour un administrateur. Aucun
jeton n'accède à `/auth/…` ni à `/users…` (403) : il ne gère ni comptes, ni
mots de passe, ni double authentification, ni jetons.

| Route | Accès | Rôle |
|---|---|---|
| `GET /auth/status` | public | `{ "required", "accounts", "setup", "user": { "username", "role", "cameras", "read_only" } \| null }` (`cameras` : caméras visibles, `null` = toutes ; `read_only` : jeton en lecture seule) |
| `POST /auth/login` | public | `{ "username", "password", "code"? }` → utilisateur + cookie ; 401 `bad_credentials`, `totp_required` ou `bad_code` ; 429 |
| `POST /auth/logout` | session | 204, cookie effacé |
| `POST /auth/setup` | public, sans aucun compte | crée le premier administrateur et ouvre sa session ; 409 ensuite |
| `PUT /auth/password` | session | `{ "current", "new" }` (8 caractères min.) ; ferme les sessions du compte |
| `GET /auth/totp` | session | `{ "enabled", "recovery_codes_left" }` |
| `POST /auth/totp/setup` | session | nouveau secret, actif seulement après `enable` (10 min pour le confirmer) : `{ "secret", "uri" (otpauth://), "qr_svg" }` ; 400 si déjà actif |
| `POST /auth/totp/enable` | session | `{ "code" }` (premier code de l'application) → `{ "recovery_codes": [10] }`, donnés une seule fois ; 400 si le code est faux |
| `POST /auth/totp/disable` | session | `{ "password" }` → 204 ; 403 si le mot de passe est faux |
| `GET /auth/tokens` | session | `[{ "id", "name", "read_only", "created_ms", "last_used_ms" \| null }]`, du plus récent au plus ancien, sans le jeton |
| `POST /auth/tokens` | session | `{ "name" (1 à 60 caractères), "read_only"? }` → le jeton créé, avec `"token"` (seule fois où il est donné) ; 50 par compte |
| `DELETE /auth/tokens/{id}` | session | révoque un jeton du compte ; 404 sinon |
| `DELETE /users/{nom}/totp` | admin | retire la double authentification d'un compte (téléphone et codes de secours perdus) |
| `GET /users` · `POST /users` | admin | `[{ "username", "role", "created_ms", "cameras", "totp" }]` ; corps `{ "username", "password", "role", "cameras"? }` |
| `PUT /users/{nom}` · `DELETE /users/{nom}` | admin | `{ "password"?, "role"?, "cameras"? }` ; mot de passe ou rôle changé : ferme ses sessions ; `cameras` (lecteur) : liste d'identifiants existants, ou `null` pour toutes (400 pour une caméra inconnue), appliqué tout de suite ; 409 pour le dernier administrateur |
| `GET /usage?period=1h\|24h\|7d` | session | consommation au fil du temps (`capabilities.usage`, avec la base), voir plus bas |
| `GET /audit?before=&limit=&action=` | admin | journal d'activité, du plus récent au plus ancien : `[{ "id", "at_ms", "username" \| null, "client", "action", "status" }]` ; `limit` 100 par défaut, 500 au plus ; `before` : `id` de la dernière ligne reçue, pour la page suivante ; `action` : seulement les lignes dont l'action commence par ce texte (`mcp:` pour les outils MCP) |

**Consommation au fil du temps** (`capabilities.usage`, avec la base de
données). Toutes les 2 s, RustNVR relève le serveur (processeur et mémoire de
RustNVR et de ses FFmpeg, puce graphique, processeur et mémoire de la
machine, débit reçu des caméras) et chaque caméra (ses FFmpeg — détection,
conversion du direct, webcam USB — et son fil d'enregistrement, son débit,
ses analyses d'IA) ; chaque minute, la moyenne et le pic de chaque mesure
vont dans `usage_minutes`, gardés 7 jours. La réception RTSP tourne dans le
fond commun de RustNVR et reste dans les chiffres du serveur. `GET
/usage?period=24h` (`1h` : points d'une minute, `24h` : 5 min, `7d` :
30 min) :

```json
{ "period": "24h", "step_ms": 300000, "from_ms": 1764300000000, "to_ms": 1764386400000,
  "cores": 4, "memory_total_bytes": 2147483648,
  "series": [
    { "camera": null, "points": [{ "t": 1764300000000, "cpu": [38.2, 95.0], "mem": [6.1e8, 6.4e8],
        "gpu": [4.0, 22.0], "host_cpu": [21.0, 48.5], "host_mem": [1.3e9, 1.4e9],
        "kbps": [9800, 12500], "ai_count": 12, "ai_ms": 2160 }] },
    { "camera": "garage", "points": [{ "t": 1764300000000, "cpu": [3.1, 7.9], "mem": [5.2e7, 5.3e7],
        "kbps": [2100, 2900], "ai_count": 4, "ai_ms": 720 }] } ] }
```

Chaque mesure est `[moyenne, pic]` sur le point (moyenne des minutes, pic le
plus haut) ; absente quand elle n'est pas mesurée (`gpu`, `host_*` : serveur
seulement ; une caméra sans processus a `cpu` et `mem` à 0). `cpu` est en %
d'un cœur, `host_cpu` en % de tous les cœurs, `mem` et `host_mem` en octets,
`kbps` en kbit/s. Un lecteur limité à certaines caméras ne reçoit que les
siennes (et le serveur). 400 pour une autre période, 503 sans base.

**Journal d'activité** (`capabilities.audit`, avec la base de données). Une
ligne par connexion (`action` = `login`), connexion refusée (`login_failed`,
page de connexion ou HTTP Basic, avec le nom saisi) et par requête qui
modifie quelque chose (`action` = `MÉTHODE /chemin` sans `/api/v1`, par
exemple `PUT /settings`, `POST /cameras/jardin/export`), avec le compte,
l'adresse du client (celle que donne le proxy déclaré dans
`web.trusted_proxies`) et le code HTTP de la réponse (une tentative refusée à
un lecteur est notée avec son 403). Ne sont pas notés : les lectures (`GET`),
l'ouverture du direct, les déplacements PTZ, les tests de connexion et la
recherche sur le réseau. Le serveur MCP (`POST /mcp`) n'est pas noté comme une
route : chaque appel d'un outil de niveau `act` ou `admin` (réussi, refusé ou
en échec) donne une ligne `mcp:<outil>` (par exemple
`mcp:set_detection_paused`) ; ses lectures ne sont pas notées. Gardé 180 jours
et 50 000 lignes au plus.

**Erreurs.** Code HTTP approprié et corps :

```json
{ "error": { "code": "not_found", "message": "no camera \"x\"" } }
```

Codes : `not_found` (404), `bad_request` (400), `unavailable` (503), `internal` (500). Une route
inconnue sous `/api/v1` renvoie toujours un 404 JSON (jamais l'interface).
`401` sans corps JSON, avec `WWW-Authenticate: Basic realm="RustNVR"`.

**En-têtes de sécurité** sur toutes les réponses : `X-Content-Type-Options:
nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`.

**Ingress Home Assistant.** Une requête avec `X-Ingress-Path:
/api/hassio_ingress/<jeton>` (chemin simple : `/segment/…`, caractères
`[A-Za-z0-9._~-]`, 256 caractères au plus ; sinon ignoré) reçoit
`X-Frame-Options: SAMEORIGIN` et `frame-ancestors 'self'`, et l'interface
(`index.html`) y est servie avec ses adresses sous ce préfixe et `<meta
name="rustnvr-base">`. Les URL des réponses JSON (`url`, `thumbnail_url`,
`preview`) restent en `/api/v1/…` : l'interface y ajoute le préfixe.

**Secrets.** Aucune réponse ne contient de chemin RTSP, d'identifiant ni de
mot de passe de caméra : seul `rtsp://hôte:port` est exposé.

## Routes implémentées

Toutes sont couvertes par `crates/rustnvr-api/tests/api.rs` et ont été
vérifiées contre un serveur réel.

### `GET /api/v1/health`

`{ "status": "ok" }` tant que le serveur tourne. **Sans authentification**,
comptes ou non, et sans aucune information : c'est le contrôle de santé de
l'image Docker (`rustnvr health -c config.toml` l'appelle sur le port de
`web.listen`, en HTTPS si le serveur sert du TLS, certificat non vérifié
puisque c'est la même machine ; code de sortie 0 ou 1).

### `GET /api/v1/languages` · `GET /api/v1/languages/{code}`

Fichiers de traduction de l'interface posés à côté de la configuration :
`<dossier de config.toml>/lang/<code>.json`, un objet JSON « clé → texte »
comme ceux de `web/src/locales/` (2 Mo au plus), prioritaire sur le fichier
livré pour les clés qu'il a. **Publiques**, comme `/auth/status` : la page
de connexion est traduite aussi, et ces fichiers ne contiennent rien de
secret. Les fichiers livrés avec l'interface (`web/src/locales/`, installés
dans `<static_dir>/lang/` avec leur liste `lang/index.json`) sont de simples
fichiers statiques, hors de ces routes.

- `GET /languages` → `{ "languages": [ { "code": "da", "name": "Dansk", "translated": 1840 } ] }`,
  trié par code ; `code` : nom du fichier sans `.json` (`da`, `pt-br`,
  `zh-hant`… : 2 ou 3 lettres minuscules, puis éventuellement `-` et 2 à 8
  lettres ou chiffres ; `fr` et `en` compris, pour changer quelques mots) ;
  `name` : le texte de la clé `language.name` (nom de la langue dans la
  sienne), absent si le fichier n'en a pas ; `translated` : textes non vides. Un fichier illisible ou qui n'est pas un objet de textes est
  ignoré (avertissement dans le journal). Sans dossier : liste vide.
- `GET /languages/{code}` → l'objet du fichier ; 404 `not_found` si le code
  est invalide ou le fichier absent, 400 s'il est illisible.

### `GET /api/v1/capabilities`

Ce que le serveur sait réellement faire. L'interface s'en sert pour afficher
« non disponible » plutôt que de deviner.

```json
{ "api_version": 1, "live_video": true, "live_transcode": true, "live_webrtc": true, "snapshots": true, "events": true,
  "motion_detection": true, "camera_management": true, "camera_probe": true,
  "recordings": true, "export": true, "protect": true, "bookmarks": true, "journeys": true, "retention": true, "settings_write": true,
  "mqtt": true, "ai": false, "users": true, "audit": true, "usage": true, "backup": true, "ptz": true,
  "usb_cameras": true, "restream_port": 8554, "restream_local_only": false, "mcp": false, "mcp_available": true }
```

`mcp` : le serveur MCP répond sur `POST /mcp` (activé, base de données et au
moins un compte). `mcp_available` : il peut être activé ici (base et comptes),
voir `/mcp/settings`.

`restream_port` : port de la republication RTSP tant qu'elle est servie
(`null` sinon) ; les caméras sont à `rtsp://<hôte>:<port>/<id>` et
`rtsp://<hôte>:<port>/<id>/sub` (sous-flux), RTP dans la connexion RTSP
(TCP), avec l'identifiant et le mot de passe de la republication s'il y en a. `restream_local_only` : elle n'écoute que sur la
machine du serveur (`127.0.0.1`).

`usb_cameras` : des webcams USB (V4L2) peuvent être ajoutées comme caméras
(`usb` dans `POST /cameras`, liste dans `GET /devices/video`) ; Linux
seulement.

`ptz` : pilotage des caméras motorisées (`/cameras/{id}/ptz`, voir plus bas),
pour les caméras dont `ptz` vaut `true`.

`export` : FFmpeg fonctionne (export d'un extrait, voir plus bas).

`ai` : un fournisseur de reconnaissance d'objets est configuré (`[ai]`) et la
détection de mouvement est possible (base de données et FFmpeg).

### `GET /api/v1/system`

```json
{ "version": "0.1.0", "started_at_ms": 1793558385019, "uptime_seconds": 42,
  "auth_enabled": false, "user": null,
  "cpu_percent": 8.1, "cpu_history": [7.9, 8.4, 8.1],
  "memory_total_bytes": 8255049728, "memory_used_bytes": 836222976,
  "process_cpu_percent": 1.2, "process_rss_bytes": 13631488,
  "service_cpu_percent": 14.8, "service_memory_bytes": 169869312,
  "service_memory_limit_bytes": null, "service_scope": "container",
  "cameras_total": 4, "cameras_enabled": 3, "cameras_online": 2, "low_space": [],
  "storage_problems": [{ "name": "NAS", "problem": "/nas est sur le disque système : le partage réseau n'est pas monté" }],
  "restart_needed": false,
  "gpus": [{ "id": "card0", "name": "Intel Alder Lake-N [UHD Graphics]", "vendor": "intel",
             "driver": "i915", "device": "/dev/dri/renderD128", "status": "usable",
             "busy_percent": 12.5 }],
  "hwaccel": { "mode": "auto", "state": "active", "card": "Intel HD Graphics 530",
               "device": "/dev/dri/renderD128", "driver": "i965", "constant_qp": false,
               "detail": null } }
```

`hwaccel` : conversions H.264 (direct, relecture, exports) sur la carte
graphique, réglage `live.hwaccel`. Avec `auto`, des essais (une seconde de
mire encodée avec les réglages du direct) sont faits au démarrage et à chaque
changement du réglage : **NVENC** (`h264_nvenc`) si une carte NVIDIA est
joignable (`usable` dans `gpus`, `/dev/nvidiactl`, ou `/dev/dxg` sous WSL),
puis **VAAPI** (`h264_vaapi`) sur chaque carte Intel ou AMD `usable`, avec le
pilote par défaut puis, pour Intel, `iHD` et `i965` nommés ; la première qui
réussit est utilisée. Pour VAAPI, chaque pilote est essayé avec un débit
plafonné, puis à QP constant (`-rc_mode CQP`) : certains pilotes n'offrent que
ce mode (`iHD` libre de Debian sur une Intel UHD 630, par exemple) ;
`constant_qp: true` dit alors que le direct est à qualité constante (QP 30),
sans plafond de débit. `detail` donne la ligne de FFmpeg qui dit pourquoi un
essai a échoué, pas seulement son message final. `api` : `nvenc` ou `vaapi` ;
`device` : nœud VAAPI (`null` pour NVENC). `state` : `off` (réglage), `testing`, `active`, `no_card`
(aucune carte NVIDIA/Intel/AMD utilisable : processeur) ou `failed` (`detail` :
les erreurs des essais ; processeur). Décodage par la carte quand elle sait
(CUDA, VAAPI ; sinon par le processeur, automatiquement), filtres (taille,
masques, 8 bits 4:2:0) sur le processeur, encodage par la carte, sans images B ;
qualité constante relevée sur la carte (CQ = CRF + 6 pour NVENC, QP = CRF + 4
pour VAAPI) pour des fichiers de taille comparable. Une conversion qui échoue
sur la carte est refaite sur le processeur, et `detail` le signale.

`gpus` : cartes graphiques de la machine (Linux : `/sys/class/drm` et
`/proc/driver/nvidia`), `[]` sans carte ou hors Linux. `vendor` : `intel`,
`nvidia`, `amd`, ou `other` (adaptateur d'affichage seulement : carte virtuelle
d'une VM, puce de gestion d'un serveur). `status` : `usable` (le périphérique
de la carte est présent et RustNVR peut l'ouvrir), `not_passed` (la carte existe
mais son périphérique n'est pas transmis au conteneur), `no_permission`,
`display_only`. `name` : modèle donné par le pilote NVIDIA ou le fichier
`pci.ids`, sinon fabricant et identifiants PCI. `busy_percent` : part du temps
où la carte a travaillé sur les 2 dernières secondes, tous utilisateurs
confondus (CodeProject.AI compris) : `gpu_busy_percent` pour AMD, temps hors
veille RC6 pour Intel ; `null` pour NVIDIA et au premier échantillon. RustNVR
ne calcule rien lui-même sur ces cartes.

`restart_needed` : le fichier exécutable de RustNVR a été remplacé depuis le
démarrage (mise à jour installée) ; l'interface affiche alors un bandeau
demandant de redémarrer le serveur.

`low_space` : noms des points de stockage à court d'espace (occupation au-delà de
`storage.low_space_percent`, 90 % par défaut, ou espace libre sous leur réserve),
mis à jour chaque minute.

`storage_problems` : points de stockage inutilisables, vérifiés chaque minute
(5 s après le démarrage) : dossier absent, partage réseau non monté
(`require_mount`), écriture refusée (un petit fichier `.rustnvr-write-test`
est écrit puis effacé à la racine : partage monté en lecture seule…) ou
partage qui ne répond pas en 10 s. Chaque changement (dégradé, puis rétabli)
est aussi annoncé aux webhooks (`storage`), à MQTT (`<p>/storage_problem`) et
au journal ; l'interface le notifie (cloche) et le signale dans la barre du
haut.

`cpu_percent` : machine, tous cœurs ; `memory_*` : machine (sous Docker, la
machine hôte). `process_*` : le programme RustNVR seul, CPU en % d'un cœur.
`service_*` : RustNVR avec les FFmpeg qu'il lance, CPU en % d'un cœur ; lu
dans le cgroup v2 quand il ne contient que RustNVR et ses processus
(`service_scope` `container` : mêmes chiffres que `docker stats`, mémoire =
`memory.current` − `inactive_file` ; `service` : unité systemd), sinon somme
des processus (`processes`). `service_memory_limit_bytes` : limite du
conteneur ou du service, `null` sans limite. Échantillonnés toutes les 2 s
(`cpu_history` : 30 derniers points). Champs CPU/mémoire `null` hors Linux.

### `GET /api/v1/system/power` · `POST /api/v1/system/restart` · `POST /api/v1/system/stop`

Redémarrer ou arrêter RustNVR depuis Paramètres → Système (capacité
`power`). Les deux `POST` sont réservés aux administrateurs (et aux jetons
d'API en écriture) ; corps vide, réponse `202` puis le programme termine
proprement ses enregistrements et s'arrête.

```json
{ "manager": "systemd", "restart_unavailable": null, "stop_unavailable": null }
```

`manager` : `systemd` (variable `INVOCATION_ID`), `docker` (fichier
`/.dockerenv`), `home_assistant` (variable `SUPERVISOR_TOKEN`) ou `none`
(lancé à la main). RustNVR ne peut pas se relancer lui-même : un
redémarrage se termine avec le code 75, que systemd (`Restart=on-failure`,
`RestartForceExitStatus=75`) et Docker (politique `restart`) relancent ; un
arrêt se termine avec 0, que systemd laisse arrêté. `*_unavailable` dit
pourquoi un bouton ne sert à rien ici (`400` si on le demande quand même) :
arrêt sous Docker (le conteneur repartirait), les deux dans Home Assistant
(l'app se gère depuis Home Assistant), redémarrage lancé à la main.

### `GET /api/v1/cameras` · `GET /api/v1/cameras/{id}`

```json
{ "id": "entree", "name": "Entrée", "enabled": true, "recording_enabled": true,
  "has_sub_stream": false, "endpoint": "rtsp://127.0.0.1:8554",
  "status": "online", "attempt": null, "retry_in_ms": null, "last_error": null,
  "online_since_ms": 1793558385100, "codec": "h264", "width": 1280, "height": 720,
  "fps": 25.0, "bitrate_kbps": 1997,
  "sub_status": null,
  "stream": { "frames": 1150, "key_frames": 23, "bytes": 11500000, "lost_packets": 0,
              "sessions": 1, "failures": 0, "dropped_frames": 0 },
  "recorder": { "segments": 1, "frames_written": 1150, "bytes_written": 11576801,
                "frames_skipped": 0, "write_errors": 0, "discontinuities": 0 } }
```

`status` : `online` | `connecting` | `retrying` | `idle` | `stopped` |
`disabled` | `paused` (`paused: true`, voir `PUT /cameras/{id}/pause`).
`night` : `true` quand la caméra filme en vision nocturne (son image est en
noir et blanc : infrarouge), `false` en couleur, `null` tant que ce n'est
pas connu (caméra arrêtée ou hors ligne, FFmpeg absent). Mesuré chaque
minute sur une image clé du sous-flux (sinon du flux principal) réduite à
32 × 18 pixels ; l'état change après deux mesures d'affilée de l'autre côté
des seuils (couleur moyenne ≤ 2,5 : nuit, ≥ 5 : jour). `codec`, `width`, `height`, `fps`, `bitrate_kbps` ne sont
renseignés qu'en `online`. `recorder` est `null` si l'enregistrement est
désactivé. 404 si la caméra n'existe pas.

`motion` : `{ "enabled", "off_schedule", "paused", "running", "active", "error",
"picture" }` — détection
activée pour cette caméra, hors des plages de sa programmation en ce moment
(arrêtée jusqu'à la suivante), détection en pause sur toutes les caméras (voir
`PUT /detection/pause`), images en cours d'analyse, événement en cours,
dernière erreur du décodeur, et ce qui ne va pas dans l'image alors que le
flux arrive : `"frozen"` (la même image depuis 5 min), `"covered"` (devenue
d'un coup uniforme depuis 1 min : objectif couvert, lumière éteinte) ou
`null`. Vu par la détection pendant qu'elle tourne, sauf avec
`no_picture_check` (voir `/cameras/{id}/motion`).

`managed` vaut `true` pour une caméra ajoutée depuis l'interface (stockée dans
`cameras.ui.toml`) ; `edit` donne alors ses réglages modifiables
(`main_url`, `sub_url`, `username`, `has_password`, `transport`,
`onvif_port`), **jamais le mot de passe**. Pour les caméras de `config.toml`,
`edit` est `null`.

La liste suit l'ordre choisi dans l'interface (`PUT /camera-order`), puis
celui de la configuration pour les caméras qui n'y sont pas.

`ptz` : un service ONVIF est réglé pour la caméra (`onvif` dans la
configuration) ; l'interface propose alors le pilotage PTZ. Que la caméra
soit vraiment motorisée ne se sait qu'en l'interrogeant (`GET …/ptz`).

### `GET /api/v1/camera-order` · `PUT /api/v1/camera-order`

```json
{ "cameras": ["portail", "jardin", "garage"], "hidden": ["trackmix-zoom"] }
```

Ordre des caméras choisi dans l'interface (glisser-déposer de la vue
d'ensemble), gardé dans la base : le même sur tous les appareils et pour
tous les comptes. `GET` le donne (liste vide : ordre de la configuration) ;
`PUT` (administrateurs) le remplace — identifiants valides, sans doublon,
1000 au plus, sinon 400 ; liste vide : retour à l'ordre de la
configuration ; 503 sans base de données. Les caméras absentes de la liste
viennent ensuite, dans l'ordre de la configuration. Le changement est
annoncé sur le WebSocket (`cameras`). Un compte limité à certaines
caméras ne reçoit que celles-ci dans `cameras` et `hidden`.

`hidden` : les caméras masquées de la vue d'ensemble (bouton « œil » de
chaque vignette), pour tous les appareils et tous les comptes ; elles
enregistrent toujours et restent dans Lecture, Vidéos, Événements, les
notifications et le mur d'écrans (qui a sa propre liste). `GET` la donne
toujours ; un `PUT` sans `hidden` la garde telle quelle (mêmes contrôles que
`cameras`).

### `GET /api/v1/wall` · `PUT /api/v1/wall`

```json
{ "cameras": ["portail", "garage"], "columns": 2, "focus": true }
```

Réglage général du mur d'écrans (`/mur`), gardé dans la base (table
`wall_settings`) : le même sur tous les appareils, le panneau Home Assistant
compris. `cameras` : caméras affichées, dans cet ordre (vide : toutes, dans
l'ordre des caméras) ; `columns` : 1 à 4 par ligne (`null` : selon le
nombre) ; `focus` : la caméra en mouvement est agrandie. Champs absents :
ces valeurs par défaut. `GET` est ouvert à tous les comptes (un compte
limité à certaines caméras ne reçoit que celles-ci) ; `PUT`
(administrateurs) le remplace et renvoie le réglage enregistré —
identifiants valides sans doublon, `columns` hors de 1 à 4 : 400 ; 503 sans
base de données. Une adresse `/mur?cameras=…&cols=…&focus=0` garde ses
propres réglages sur un écran (favori d'une tablette).

### `GET /api/v1/journeys/settings` · `PUT /api/v1/journeys/settings` · `GET /api/v1/journeys/{id}`

Trajets entre caméras (`capabilities.journeys`, 503 sans base de données).
Les flèches disent quelle caméra peut suivre quelle autre :

```json
{ "links": [
  { "from": "sonnette", "to": "garage", "max_delay_s": 30, "both_ways": true },
  { "from": "sonnette", "to": "entree", "max_delay_s": 30, "both_ways": true },
  { "from": "garage", "to": "entree", "max_delay_s": 60, "both_ways": true },
  { "from": "entree", "to": "salon", "max_delay_s": 30, "both_ways": true } ] }
```

Gardées dans la base (table `journey_settings`), les mêmes pour tous.
`max_delay_s` : de 1 à 600 (30 par défaut), le temps le plus long entre la
fin de l'événement sur `from` et le début de celui sur `to` ; `both_ways`
(vrai par défaut) : aussi de `to` vers `from`. `GET` est ouvert à tous les
comptes et ne renvoie pas les flèches d'une caméra supprimée depuis ; `PUT` (administrateurs) les remplace : caméras connues, pas de
flèche d'une caméra vers elle-même ni en double (dans un sens ou l'autre),
64 au plus, sinon 400.

Un événement où l'IA a reconnu un objet prend sa place dans un trajet, avec
un objet de même sorte, selon l'heure de son début : à la fin, en tête ou
au milieu (l'IA ne répond pas forcément dans l'ordre : une personne
reconnue à la 4e image d'une caméra, à la 1re de la suivante). Il faut une
flèche avec la caméra d'avant et celle d'après, et que chacune commence
dans le délai de la flèche après la fin de la précédente (encore en cours :
« maintenant »). Si deux trajets peuvent le prendre (deux personnes à la
fois), il n'en rejoint aucun. Une caméra ne revient pas deux fois dans un
même trajet. Ses événements portent alors `journey` (identifiant de
l'événement qui a ouvert le trajet, le premier reconnu par l'IA, pas
forcément le premier dans le temps ; voir `GET /events`). Le trajet est clos quand plus
aucune flèche ne peut le prolonger (délai le plus long des flèches de sa
dernière caméra écoulé) ; le WebSocket l'annonce (`journey`).

`GET /journeys/{id}` :

```json
{ "id": "41", "label": "person", "direction": "arrival",
  "start_ms": 1793607714212, "end_ms": 1793607739000, "events": [Event, …] }
```

`events` : un par caméra, dans l'ordre (seulement les caméras que voit le
compte ; 404 s'il n'en voit aucune ou si la rétention les a supprimés).
`direction` : `arrival` si chaque étape suit le sens de sa flèche,
`departure` si chacune va à contresens, `null` sinon (calculé avec les
flèches d'aujourd'hui). `end_ms` : `null` tant qu'un événement est en cours.
L'interface groupe les événements d'un trajet dans Événements et le relit
dans Lecture, ses caméras côte à côte (`/playback?camera=a,b,c&t=…`).

`POST /journeys/{id}/export` : un seul MP4 du trajet, ses caméras à la
suite (2 s avant la première, la suivante dès qu'elle voit l'objet, 2 s
après la dernière ; 5 min au plus par caméra, 10 min en tout), 1280×720,
25 images/s, H.264, avec le son (AAC) si une des caméras en a enregistré
(un silence pendant celles qui n'en ont pas), bandeau « caméra · heure » (sans bandeau si
FFmpeg n'a pas de police), masques incrustés. Même réponse que
`POST /cameras/{id}/export` (`h264: true`) et même téléchargement
(`GET /exports/{file}`, nom `trajet_AAAAMMJJ-HHMMSS_<secondes>s.mp4`).
Autorisé au rôle lecteur ; 403 pour un compte limité à certaines caméras ;
404 sans trajet ou sans enregistrement ; 409 tant qu'un de ses événements
est en cours ; 503 sans FFmpeg.

### `POST /api/v1/cameras` · `PUT /api/v1/cameras/{id}` · `DELETE /api/v1/cameras/{id}`

Gestion des caméras sans redémarrage (corps JSON obligatoire : un formulaire
d'un autre site ne peut pas les déclencher sans contrôle CORS préalable).

```json
{ "id": "garage", "name": "Garage", "enabled": true, "record": true,
  "record_destinations": ["local", "nas"], "record_mode": "motion",
  "retention_days": 7, "max_size_gb": null, "record_audio": true,
  "main": { "url": "rtsp://192.168.1.21:554/stream1", "username": "admin",
            "password": "…", "transport": "tcp" },
  "sub":  { "url": "rtsp://192.168.1.21:554/stream2", "username": "admin", "password": "…" } }
```

- `POST` crée et démarre la caméra (201 + caméra) ; `id` obligatoire,
  `[a-z0-9_-]`, `probe` réservé ; 409 `conflict` si déjà utilisé.
- `retention_days`, `max_size_gb` : rétention propre à la caméra (`null` :
  aucune), appliquée sur chaque point de stockage avant celle du point de
  stockage ; la taille s'entend par point de stockage. Renvoyées aussi dans
  `GET /cameras`.
- `record_audio` : enregistrer le son avec la vidéo (par défaut `true` à la
  création ; absent dans `PUT` : inchangé). Le son AAC est enregistré tel
  quel ; le son G.711 (PCMU, PCMA, 8 kHz mono) est converti en Opus (16 kbit/s,
  piste `Opus` du MP4, lue par les navigateurs). Les autres sons (G.726,
  G.722…) ne sont pas enregistrés.
- `record_mode` : `continuous` (défaut) ou `motion` : seulement autour des
  événements de mouvement (`recording.pre_roll_seconds` avant, au moins
  `recording.post_roll_seconds` après), ce qui suppose la détection activée
  pour la caméra. Renvoyé aussi dans `GET /cameras`.
- `PUT` remplace les réglages et redémarre la caméra (`id` dans l'URL) ;
  `password` absent ou `null` **conserve** le mot de passe enregistré.
- `onvif_port` : port du service ONVIF de la caméra, pour le pilotage PTZ
  (`null` ou absent : aucun). Il est joint sur l'adresse du flux principal,
  avec ses identifiants ; une adresse ou un utilisateur ONVIF réglés à la main
  dans `cameras.ui.toml` sont gardés.
- **Webcam USB** : `"main": null, "sub": null, "usb": { "device":
  "/dev/video0", "input_format": "mjpeg", "width": 1280, "height": 720,
  "framerate": 15, "bitrate_kbps": 2000 }` (seul `device` est obligatoire ;
  `input_format` : `mjpeg`, `yuyv422`, `h264`, `nv12`, `yuv420p`, `rgb24`,
  absent : celui de la webcam). FFmpeg lit la webcam et encode en H.264 (sur
  la carte graphique retenue pour les conversions, sinon libx264 « veryfast »,
  une image clé toutes les 2 s, débit plafonné à `bitrate_kbps`) ; avec
  `input_format: "h264"`, le H.264 de la webcam est copié sans encodage. Les
  images entrent ensuite dans le même chemin que celles d'une caméra RTSP
  (enregistrement, direct, détection, captures). Pas de son, pas de sous-flux,
  pas d'ONVIF (`onvif_port` ignoré) ; le test de connexion RTSP ne s'y
  applique pas. Dans `GET /cameras` : `endpoint` vaut `usb:/dev/video0` et
  `edit.usb` reprend ces réglages (`main_url` vide). Sans `main` ni `usb` :
  400.
- `DELETE` arrête et retire la caméra (204) ; ses enregistrements restent sur
  le disque.

### `GET /api/v1/devices/video`

Les périphériques vidéo de la machine (`/dev/videoN`), pour choisir une
webcam dans le formulaire (capacité `usb_cameras`) :

```json
{ "devices": [{ "path": "/dev/video0",
                "by_id": "/dev/v4l/by-id/usb-046d_HD_Pro_Webcam_C920-video-index0",
                "name": "HD Pro Webcam C920",
                "formats": [{ "format": "mjpeg", "compressed": true,
                              "description": "Motion-JPEG",
                              "sizes": ["640x480", "1280x720", "1920x1080"] }],
                "error": null }] }
```

`name` vient de `/sys/class/video4linux`, `by_id` (chemin qui ne change pas
quand la webcam est branchée ailleurs) de `/dev/v4l/by-id`, `formats` de
`ffmpeg -f v4l2 -list_formats all` (5 s au plus par périphérique). Une webcam
a souvent un second nœud sans images : `formats` y est vide. `error` : par
exemple « Permission denied » quand le compte de RustNVR n'est pas dans le
groupe `video`.
- Les caméras de `config.toml` sont en lecture seule : 409 `read_only`.
- Persistance : `cameras.ui.toml` à côté de `config.toml`, écrit de façon
  atomique, permissions 0600 (il contient les mots de passe des caméras).
- Après chaque changement, le WebSocket envoie `{"type":"cameras","cameras":[…]}`.

### `POST /api/v1/discovery/scan` · `POST /api/v1/discovery/streams`

Recherche des caméras du réseau local, pour pré-remplir le formulaire d'ajout
(capacité `discovery`). Rien n'est enregistré ; réservé aux administrateurs
comme toute requête qui n'est pas un `GET`.

`POST /discovery/scan` `{ "network": "192.168.1.0/24" }` (facultatif :
absent, le /24 de l'adresse de RustNVR sur la route par défaut, si elle est
privée ; de /22 à /30 seulement, sinon 400) lance en même temps, ≈ 3 s :

- **WS-Discovery** ONVIF (sonde multicast `239.255.255.250:3702`) : les
  caméras répondent avec leur adresse ONVIF, leur nom et leur modèle. Il faut
  le réseau local : sous Docker `network_mode: host` ; sous WSL (NAT), rien ne
  répond ;
- un **balayage RTSP** (ports 554 et 8554, 128 connexions à la fois, 0,5 s
  chacune) : chaque port ouvert reçoit un `OPTIONS` RTSP pour confirmer, et
  son en-tête `Server` est gardé.

```json
{ "network": "192.168.1.0/24", "took_ms": 3018,
  "devices": [{ "address": "192.168.1.35", "onvif": false, "xaddr": null,
                "name": null, "hardware": null, "rtsp_port": 554,
                "server": null, "camera": null }] }
```

`camera` : identifiant d'une caméra déjà configurée à cette adresse.

`POST /discovery/streams` `{ "address", "xaddr"?, "rtsp_port"?, "server"?,
"username"?, "password"? }` : les flux d'un appareil.

1. **ONVIF** : service de l'appareil (`xaddr`, sinon `/onvif/device_service`
   sur les ports 80, 8000, 2020, 8080, 8899), horloge de la caméra
   (`GetSystemDateAndTime`, sans authentification), puis, avec un
   `UsernameToken` WS-Security (empreinte du mot de passe, datée à l'heure de
   la caméra) : `GetDeviceInformation`, `GetCapabilities` (service média),
   `GetProfiles` et `GetStreamUri` de chaque profil. Identifiants refusés :
   `error` l'explique (certaines marques demandent un utilisateur ONVIF).
2. Sans ONVIF : les **adresses RTSP habituelles** des marques courantes
   (Hikvision, Dahua, Reolink, Tapo, Uniview, Axis, Foscam, génériques ; celle
   que nomme l'en-tête `Server` d'abord), essayées par `DESCRIBE` (5 s chacune),
   flux principal puis sous-flux.

```json
{ "onvif": true, "manufacturer": "Dahua", "model": "IPC-HDW2431T", "error": null,
  "streams": [{ "url": "rtsp://192.168.1.21:554/cam/realmonitor?channel=1&subtype=0&unicast=true",
                "label": "Main", "codec": "H265", "width": 2688, "height": 1520,
                "recordable": true }] }
```

Adresses sans identifiants, la plus grande image d'abord ; `recordable` :
H.264 ou H.265. Le mot de passe ne sert qu'à cette requête. `onvif_port` :
port du service ONVIF qui a répondu (`null` sans ONVIF), repris par le
formulaire pour le pilotage PTZ.

### `POST /api/v1/cameras/probe` · `POST /api/v1/cameras/{id}/probe`

Test de connexion (DESCRIBE, puis attente de la première image clé, 10 s par
étape). Corps de la première forme : `{ "url", "username", "password",
"transport" }` ; la seconde utilise les réglages enregistrés de la caméra.

```json
{ "streams": [ { "media": "video", "encoding": "h264", "clock_rate": 90000 } ],
  "selected": 0,
  "video": { "codec": "h264", "rfc6381_codec": "avc1.42C01F", "width": 640, "height": 360,
             "time_to_key_frame_ms": 86 },
  "preview": "/api/v1/cameras/preview/9485b146293da91afc9d38b4c104fedf" }
```

Échec : 502 `probe_failed` avec un message lisible (« la caméra refuse
l'identifiant ou le mot de passe (401) », « chemin RTSP inconnu (404) »…).

`preview` (quand une image est arrivée et que FFmpeg fonctionne) : adresse
d'un **aperçu en direct**, à usage unique, valable 2 minutes. `GET` dessus
rouvre la caméra avec le client RTSP de l'enregistrement (sans le son) et
renvoie un MJPEG `multipart/x-mixed-replace;boundary=ffmpeg` (4 images par
seconde, 640 px de large au plus, H.264 et H.265 convertis par FFmpeg) pendant
**1 minute** au plus ; une balise `<img>` l'affiche telle quelle. L'adresse et
les identifiants restent sur le serveur (seul le jeton circule). Jeton
inconnu, déjà utilisé ou expiré : 404 ; la connexion à la caméra s'arrête
quand le navigateur ferme l'image.

### `POST /api/v1/cameras/usb/preview` (admin)

Aperçu d'une webcam avant de l'enregistrer comme caméra. Corps : l'objet `usb`
de `POST /cameras` (`device`, `input_format`, `width`, `height`, `framerate`,
`bitrate_kbps`). Réponse `{ "preview": "/api/v1/cameras/preview/<jeton>" }`,
même jeton à usage unique que ci-dessus : `GET` dessus fait lire la webcam par
FFmpeg avec ces réglages (MJPEG, 4 images par seconde, 1 minute au plus).
Réglages invalides : 400 ; webcam déjà lue par une caméra activée : 409
`busy` (une webcam ne s'ouvre qu'une fois) ; FFmpeg absent : 503.

### `GET /api/v1/cameras/{id}/recordings?from={ms}&to={ms}`

Segments **terminés** chevauchant `[from, to)`, triés par début. `to > from`
et au plus 7 jours, sinon 400. Le segment en cours d'écriture n'est pas listé.
La liste vient de l'index SQLite (table `segments`, alimentée à la fin de
chaque segment et réconciliée avec les fichiers au démarrage puis toutes les
10 minutes) ; sans base de données, elle est obtenue en parcourant les
fichiers (durées lues dans les fragments fMP4, mises en cache).

```json
[ { "camera": "entree", "start_ms": 1793558385179, "end_ms": 1793558415179,
    "duration_ms": 30000, "bytes": 7569934,
    "url": "/api/v1/recordings/local/entree/2026-11-01/20261101T183945.179Z.mp4" } ]
```

### `GET /api/v1/cameras/{id}/playlist.m3u8?from={ms}&to={ms}`

Playlist HLS (VOD, version 7, fMP4) des segments terminés de la période, pour
une lecture sans pause entre les fichiers (hls.js, HLS natif de Safari et
d'iOS, VLC, FFmpeg). Chaque fichier est un segment HLS adressé par plages
d'octets (`EXT-X-MAP` = `ftyp`+`moov`, `EXT-X-BYTERANGE` = fragments), sans
copie ni réencodage ; `EXT-X-DISCONTINUITY` entre fichiers (horodatages
remis à zéro), `EXT-X-PROGRAM-DATE-TIME` = début réel de chaque fichier.
Mêmes limites de période que la liste ci-dessus ; 404 s'il n'y a rien.
Les fichiers y sont désignés relativement à la playlist
(`../../recordings/…`) : elle fonctionne aussi derrière un préfixe.

### `GET /api/v1/recordings/{destination}/{camera}/{day}/{file}`

Fichier MP4 fragmenté d'un segment (`video/mp4`), avec prise en charge des
requêtes `Range` (206) pour le positionnement dans `<video>`. Chaque
composant est validé (point de stockage connu, identifiant de caméra,
`AAAA-MM-JJ`, nom de segment) :
toute autre forme, y compris `..` encodé, renvoie 400.

`DELETE` (administrateur) : supprime le segment et l'oublie dans l'index,
204. 409 s'il touche une période protégée (`/protected`) ; 404 s'il n'existe
pas. Un segment encore en écriture (`.mp4.part`) n'a pas de nom valide : 400.

`?thumbnail=1` : sa première image en JPEG, 320 px de large (page Vidéos),
faite une fois par FFmpeg (deux à la fois au plus) et gardée une semaine
(300 Mo au plus, dans `<data_dir>/recording-pictures`) ; 500 si FFmpeg n'en
tire rien.

`?transcode=h264` : copie H.264 du segment (image convertie par FFmpeg, au plus
1280 px de large ; son copié), pour un navigateur qui ne décode pas le H.265.
La copie est faite une fois (une conversion à la fois, ≈ 4 s pour une minute
de H.265 2304×1296 sur un processeur de bureau), gardée en cache (24 h, 2 Go
au plus, dans `<data_dir>/h264-cache`), puis servie avec `Range`. 503 si
`live.transcode = false`. L'interface l'utilise d'elle-même : fichier par
fichier, en préparant le suivant pendant la lecture.

### `GET /api/v1/bookmarks?from={ms}&to={ms}[&camera=]` · `POST /api/v1/bookmarks` · `DELETE /api/v1/bookmarks/{id}`

```json
{ "id": 4, "camera": "portail", "at_ms": 1793557400000, "note": "Livraison colis",
  "author": "admin", "created_ms": 1793560000000 }
```

Signets de la timeline : un moment d'une caméra avec une note, pour le
retrouver sans tout relire. Nécessite la base de données
(`capabilities.bookmarks`, sinon 503). `GET` : les signets de la période
(31 jours au plus, 2000 au plus), du plus ancien au plus récent, sur les
caméras que voit le compte. `POST` (administrateurs) : `{ "camera", "at_ms",
"note" }`, note de 1 à 200 caractères ; 201 et le signet ; `author` est le
compte connecté. `DELETE` : 204, 404 si inconnu. Un signet ne protège pas la
vidéo de la rétention, et reste quand elle est effacée.

### `GET /api/v1/protected` · `POST /api/v1/protected` · `DELETE /api/v1/protected/{id}`

Enregistrements protégés : les segments d'une période ne sont jamais effacés,
ni par la rétention (par caméra et par point de stockage), ni par la réserve
d'espace libre (`min_free_gb`), sur tous les points de stockage. Nécessite la
base de données (`capabilities.protect`).

```json
POST { "camera": "jardin", "start_ms": 1792497620000, "end_ms": 1792497650000, "note": "colis" }
→ 201 { "id": 1, "camera": "jardin", "start_ms": 1792497620000, "end_ms": 1792497650000,
        "note": "colis", "created_ms": 1793728513827 }
```

- Un segment est gardé s'il peut contenir une image de la période : il
  commence avant la fin de la période et au plus 2 × `segment_seconds` + 60 s
  avant son début.
- 31 jours au plus par protection, note de 200 caractères au plus ; 404 pour
  une caméra inconnue, 400 pour une période invalide.
- `GET` : toutes les protections, les plus récentes d'abord. `DELETE` : 204,
  puis 404. `POST` et `DELETE` sont réservés aux administrateurs.
- Si la liste ne peut pas être lue (base indisponible pendant un passage), rien
  n'est effacé à ce passage.

### `POST /api/v1/cameras/{id}/export` · `GET /api/v1/exports/{file}`

Export d'un extrait en un seul fichier MP4, en deux temps : la première
requête prépare le fichier et ne répond qu'une fois prêt (ou avec la raison de
l'échec), la seconde le télécharge.

```json
{ "from_ms": 1793712322000, "to_ms": 1793712382000, "h264": false }
```

Réponse :

```json
{ "url": "/api/v1/exports/96729-1--jardin_20261103-142522_60s.mp4",
  "name": "jardin_20261103-142522_60s.mp4", "bytes": 7035700,
  "duration_ms": 60000, "start_ms": 1793712321500, "h264": false }
```

Les segments de la période sont mis bout à bout par FFmpeg (les périodes sans
enregistrement sont sautées ; `duration_ms` est la durée réellement
enregistrée). Sans conversion, image et son sont copiés tels quels et l'extrait
commence à l'image clé qui précède `from_ms` (`start_ms` l'indique) : quelques
dizaines de millisecondes. Avec `"h264": true`, l'image est convertie en H.264
(libx264, pleine résolution ; son copié) et l'extrait commence exactement à
`from_ms` : ≈ 4 s pour une minute de H.265 2304×1296.

2 heures au plus par extrait, un export à la fois. 400 si la période est
invalide, 404 sans enregistrement sur la période, 503 sans FFmpeg
(`capabilities.export`). Autorisé au rôle lecteur (rien n'est modifié).

`GET /api/v1/exports/{file}` sert le fichier préparé (`Range` pris en charge,
`Content-Disposition: attachment` avec le nom proposé). Les fichiers sont dans
`<data_dir>/exports` et supprimés au bout de 15 minutes ; 404 ensuite ou pour
tout autre nom.

### `GET /api/v1/clips/{file}`

Clip vidéo d'un événement terminé (voir `clips` de `GET /api/v1/mqtt`), nom
`<32 chiffres hexadécimaux>.mp4`. **Sans compte** quand les comptes sont
activés : le nom (128 bits tirés au hasard) sert de secret, donné seulement
sur MQTT et aux webhooks JSON, comme les images publiées sur MQTT ; avec les
identifiants de `config.toml` seuls (sans comptes), Basic reste demandé.
`Range` pris en charge ; 404 pour tout autre nom ou un clip supprimé.

### `GET /api/v1/cameras/{id}/timelapses` · `GET|POST /api/v1/cameras/{id}/timelapses/{day}`

Time-lapses quotidiens d'une caméra (`timelapse` de ses réglages de
détection). `{day}` est un jour local du serveur, `AAAA-MM-JJ`.

```json
[ { "day": "2026-11-18", "bytes": 18734211, "destination": "nas" } ]
```

- `GET …/timelapses` : la liste, du plus récent au plus ancien (un par jour,
  sur tous les points de stockage), avec ceux en chemin (depuis la
  2026.11.10) : `{ "day", "state", "bytes", "destination", "percent"?,
  "error"? }`. `state` : `ready` (la vidéo est là), `waiting` (un autre
  passe avant : un à la fois), `making` (`percent` : 0 à 99, la part
  des enregistrements du jour déjà lue par FFmpeg, `rchar` de
  `/proc/<pid>/io` ; son rapport `-progress` reste à 0 jusqu'à la fin) ou `failed` (`error` : pourquoi, en français ; gardé en
  mémoire jusqu'au prochain essai ou au redémarrage). Un jour refait prend
  la place de sa vidéo tant qu'il est en chemin ; `bytes` vaut 0 et
  `destination` est vide hors `ready`. L'interface relit la liste toutes
  les 3 s tant qu'un time-lapse attend ou se fait.
- `GET …/timelapses/{day}` (ou `{day}.mp4`) : la vidéo MP4 (`Range` pris en
  charge) ; 404 s'il n'y en a pas ce jour-là, 400 pour un jour mal écrit.
- `DELETE …/timelapses/{day}` (admin) : arrête le
  time-lapse de ce jour s'il attend ou se fait (FFmpeg arrêté, fichier
  `.part` effacé, la vidéo d'avant gardée ; celui de la nuit n'est pas
  refait), sinon supprime sa vidéo sur tous les points de stockage et
  oublie un échec. 204 ; 404 s'il n'y a rien.
- `POST …/timelapses/{day}` (admin) : la prépare maintenant, en arrière-plan,
  et répond 202 tout de suite (celle qui existait est remplacée) ; 400 sans
  FFmpeg. L'échec éventuel est dans le journal.

Chaque nuit (vérifié toutes les 30 min), celui de la veille est fait pour les
caméras activées qui l'ont demandé, une caméra à la fois, avec `nice -n 19` :
FFmpeg ne décode que les images clés des segments du jour, en garde une par
minute d'enregistrement, noircit les masques de confidentialité, réduit à 720
lignes au plus et passe 30 images par seconde (une journée continue ≈ 48 s,
H.264 libx264, sans son). Rangé dans
`<point de stockage>/.timelapse/<caméra>/<AAAA-MM-JJ>.mp4` (celui du premier
segment du jour, dossier à point ignoré par la rétention et l'index), effacé
au bout de 30 jours. Deux essais au plus par jour et par caméra.

### `GET /api/v1/cameras/{id}/timelapse-rules/{rule}` · `GET|POST|DELETE …/{rule}/{name}`

Depuis la 2026.12.02. Vidéos d'un time-lapse au choix d'une caméra (`rule` :
`id` d'une entrée de `timelapses` de ses réglages de détection). `{name}` est
la période de la vidéo : `AAAA-MM-JJ` (jour), `AAAA-Wss` (semaine ISO, du
lundi au dimanche), `AAAA-MM` (mois), `AAAA-Qn` (trimestre, 1 à 4),
`AAAA-Hn` (semestre, 1 ou 2) ou `AAAA` (année).

- `GET …/{rule}` : la liste, comme `GET …/timelapses` (`day` porte le nom de
  la période), avec celles en chemin (`percent` : la part des jours de la
  période déjà traités, puis 90 pendant l'assemblage). `coverage` (0 à 100,
  absent s'il n'est pas connu) : la part des heures de la règle qui avaient
  un enregistrement sur la période (une caméra qui n'enregistre que sur
  mouvement laisse des trous, sautés dans la vidéo) ; gardée dans
  `<période>.cover` à côté de la vidéo.
- `GET …/{rule}/{name}` (ou `{name}.mp4`) : la vidéo (`Range` pris en
  charge) ; `latest` : la plus récente (adresse fixe pour Home Assistant,
  avec un compte).
- `POST …/{rule}/{name}` (admin) : la fait maintenant avec les jours de la
  période jusqu'à la veille (une période en cours donne une vidéo partielle,
  refaite à sa fin), en arrière-plan ; 202, 400 sans FFmpeg, pour une règle
  inconnue ou une période qui n'a pas commencé.
- `DELETE …/{rule}/{name}` (admin) : l'arrête si elle se fait, sinon la
  supprime ; 204, 404 s'il n'y a rien.
- `POST /api/v1/cameras/{id}/timelapse-once/{name}` (admin) : fait la vidéo
  `name` une fois avec les réglages envoyés (un objet de `timelapses` ; son
  `id`, son `name` et `keep_days` ne servent pas), sans rien enregistrer
  dans les réglages. Elle est rangée, listée, servie et supprimée comme la
  règle `demande` (identifiant réservé), gardée 30 jours ; ses images sont
  reprises à chaque fois puis effacées. Une à la fois par caméra (400
  sinon) ; 202.

Chaque nuit (vérifié toutes les 30 min), pour les trois derniers jours,
une fois les heures de la règle passées (plus 15 min) : FFmpeg prend les
images du jour en une passe (`nice -n 19`, images clés seulement, une toutes
les `every_s` secondes au plus sans doublon, masques noircis, hauteur de la
règle) dans `<stockage>/.timelapse/<caméra>/rules/<règle>/pictures/<jour>/`
(un fichier `done` marque le jour fait, même sans image). Le jour où sa
période finit, la vidéo `<nom>.mp4` est assemblée à côté (H.264, `fps` images
par seconde), annoncée sur MQTT (`<p>/<caméra>/timelapse`) et aux webhooks
JSON `timelapse`, puis les images de la période sont effacées. Les vidéos
sont effacées `keep_days` jours après la fin de leur période ; celles d'une
règle supprimée au bout de 30 jours, ses images tout de suite. Un time-lapse
à la fois avec les quotidiens ; deux essais au plus par nuit.

### `GET /api/v1/cameras/{id}/live` (WebSocket)

Direct vidéo, sans décodage ni réencodage, pour Media Source Extensions :

1. texte `{"type":"init","codec":"avc1.4D401F","codecs":"avc1.4D401F,mp4a.40.2","audio":"mp4a.40.2","width":1920,"height":1080}`
   — `codec` : codec vidéo ; `codecs` : ce que le client passe à
   `MediaSource.isTypeSupported('video/mp4; codecs="…"')` ; `audio` : codec du
   son, ou `null` ;
2. binaire : segment d'initialisation MP4 (`ftyp` + `moov`) ;
3. binaire : un fragment `moof` + `mdat` par image, à partir d'une image clé.

Paramètres :

- `stream=main|sub` : flux de la caméra (par défaut `sub` s'il est configuré,
  sinon `main` ; `sub` sans sous-flux retombe sur `main`) ;
- `audio=1` : inclure le son de la caméra (piste AAC dans le même flux), si
  elle en envoie et que son son est enregistré (`record_audio`) ; avec
  `transcode`, le son contourne FFmpeg (seule l'image est convertie) ;
- `transcode=h264` : recevoir une conversion H.264 faite par FFmpeg, pour un
  navigateur qui ne décode pas le codec d'origine (H.265 dans Firefox). Une
  seule conversion par caméra et par flux, partagée par les spectateurs,
  arrêtée 10 s après le départ du dernier ; 503 si `live.transcode = false`.
  En cas d'échec (FFmpeg absent, erreur), la connexion est fermée avec une
  raison commençant par `transcode:`.

Le serveur conserve les images depuis la dernière image clé (≤ 4 Mio par
caméra) pour qu'un nouveau spectateur voie l'image immédiatement. Il ferme la
connexion (code 1000, raison explicite) si le flux change (reconnexion de la
caméra, nouveaux paramètres) ou si le client prend trop de retard ; le client
se reconnecte. 404 si la caméra n'existe pas ou n'est pas connectée ; 503
`unavailable` au-delà de 8 spectateurs par caméra (WebSocket et WebRTC, flux principal et secondaire, avec ou sans conversion, confondus). Aucun coût côté serveur
quand personne ne regarde.

### `POST /api/v1/cameras/{id}/live/webrtc` (WHEP, prototype)

Direct à faible latence par WebRTC, sans réencodage pour une caméra H.264.
Signalisation WHEP sans « trickle » : le corps est l'offre SDP du navigateur
(`Content-Type: application/sdp`, vidéo en réception seule, et son en réception
seule si voulu, candidats ICE déjà rassemblés) ; la réponse est `201 Created`, `Content-Type: application/sdp`,
avec la réponse SDP du serveur.

- `stream=main|sub` : comme pour `/live` ;
- son : envoyé en Opus quand l'offre contient une piste audio et que le son de
  la caméra est de l'Opus (G.711 converti) ; l'AAC ne passe pas en WebRTC ;
- caméra H.265 : envoi direct si l’offre accepte le profil Main, le palier
  Main et le niveau de la caméra (jusqu’à 6.0) et si VPS/SPS/PPS sont disponibles.
  Sinon, ou avec `transcode=h264`, conversion H.264 (503 si désactivée).
  Le type de charge et le niveau retenus dans la réponse SDP sont vérifiés avant
  l’envoi. Si les paramètres de la caméra deviennent incompatibles, la session
  est fermée avant l’envoi de la première image incompatible. Le client doit
  alors renégocier. Les caméras H.264 restent en envoi direct ;
- une ligne vidéo de port zéro reste recevable si son MID figure dans le
  groupe BUNDLE (`max-bundle`) ;
- le plafond de 8 spectateurs est commun avec `/live` (503 au-delà).
  La réponse H.265 fournit un en-tête opaque `X-RustNVR-Replace`. Lors du
  repli, le client le renvoie dans le POST `transcode=h264` pour reprendre
  la place de la session précédente, même avant la connexion ICE. Usage
  unique, limité au même compte, à la même caméra et au même flux. Un
  identifiant absent ou périmé entraîne une admission ordinaire. Sans piste
  vidéo compatible en émission, la réponse est 400 et la session précédente
  reste active. Son identifiant reste utilisable pour une nouvelle tentative ;
- candidats ICE « host » uniquement (pas de STUN/TURN) : l'adresse locale par
  laquelle le serveur joint le client, une socket UDP à port éphémère par
  spectateur. Le navigateur doit pouvoir joindre le serveur en UDP (réseau
  local, VPN) ; sinon ICE échoue et l'interface propose le direct standard ;
- la session se termine quand le navigateur ferme la connexion, quand le flux
  s'arrête, ou après 20 s sans connexion établie ;
- erreurs : 400 (offre SDP invalide ou refusée, flux inconnu), 404 (caméra
  inconnue ou sans flux), 503 (pas d'image récente, conversion indisponible), au format d'erreur habituel.

### `GET /api/v1/storage`

Calculé depuis l'index des segments (SQLite, à jour à chaque segment
terminé ; les suppressions sont vues à la réconciliation, toutes les
10 min) et mis en cache 30 s côté serveur ; sans base de données, ou tant
que l'index est vide juste après le démarrage, en parcourant les fichiers,
mis en cache 5 min.

```json
{ "recordings_dir": "/var/lib/rustnvr/recordings",
  "destinations": [ … ], "default_destination": "nas",
  "disk": { "total_bytes": 1081101176832, "used_bytes": 11106127872, "free_bytes": 1014891024384 },
  "recordings_bytes": 157800000,
  "cameras": [ { "camera": "entree", "bytes": 78800000, "segments": 11,
                 "oldest_ms": 1793558385179, "newest_ms": 1793558685179 } ],
  "days": [ { "day": "2026-11-01", "bytes": 157800000 } ],
  "fill_rate_bytes_per_day": null, "estimated_days_until_full": null,
  "steady": false, "retention_configured": false, "computed_at_ms": 1793558727000 }
```

`fill_rate_bytes_per_day` et `estimated_days_until_full` restent `null` tant
qu'il y a moins d'une heure d'enregistrements ; ils sont calculés pour le
disque local, à partir de ses seuls enregistrements. `disk` est le disque du
dossier des enregistrements ; `cameras` et `days` comptent tous les points de
stockage. `destinations` donne chaque point de stockage (même forme que
ci-dessous) avec, en plus, `recordings_bytes` et
`estimated_days_until_full` : jours avant que son disque soit plein au rythme
de ses propres enregistrements (`null` avec moins d'une heure
d'enregistrements, quand aucune caméra n'y enregistre, quand il est stable,
et pour S3/SFTP dont le disque n'est que le dossier d'attente), et `steady` :
sa conservation libère la place au rythme où elle se remplit, il ne sera
jamais plein (espace libre gardé, ou `retention_days` × rythme ou
`max_size_gb` qui tient dans ses enregistrements plus l'espace libre). Le
`estimated_days_until_full` et le `steady` du haut sont ceux du disque
local. `default_destination` est le point de stockage par défaut
(`storage.default_destination`, ou `local` s'il n'existe plus), toujours à
jour malgré le cache. `retention_configured` vaut `true` si au moins un point
de stockage a une limite.

### `GET /api/v1/storage/destinations` · `POST` · `PUT /api/v1/storage/destinations/{id}` · `DELETE …/{id}`

Points de stockage : le disque local (`local`, toujours présent) et des
dossiers sur des partages réseau **montés** dans le système (NAS en SMB/CIFS
ou NFS), écrits directement comme un disque local.
Pour un compte lecteur, `remote` ne contient ni `access_key_id` (S3) ni
`username` (SFTP).

```json
[ { "id": "nas", "name": "NAS salon", "kind": "nas", "path": "/mnt/nas/rustnvr",
    "managed": true, "require_mount": true, "available": true, "unavailable_reason": null,
    "disk": { "total_bytes": 4000000000000, "used_bytes": 1200000000000, "free_bytes": 2800000000000 },
    "retention_days": 30, "max_size_gb": null, "min_free_gb": 50, "low_space": false,
    "used_by": ["garage"], "recordings_bytes": null } ]
```

Corps de `POST` / `PUT` : `{ "id" (POST seulement), "name", "path",
"require_mount", "retention_days", "max_size_gb", "min_free_gb" }`. Les trois routes
d'écriture renvoient la liste à jour.

- `require_mount` (défaut `true`) : le dossier n'est utilisé que s'il existe
  **et** se trouve sur un autre système de fichiers que `/`. Un partage
  démonté laisse un dossier vide sur le disque système : sans ce contrôle,
  RustNVR remplirait silencieusement le disque système.
- À la création ou modification, le dossier doit exister, satisfaire
  `require_mount` et être accessible en écriture, sinon 400 `invalid`.
- `local` : seule la rétention est modifiable (`name` et `path` ignorés) ;
  elle remplace celle de `config.toml`. Ne peut pas être supprimé.
- Points de stockage de `config.toml` (`managed: false`) : 409 `read_only`.
- `DELETE` : 409 `conflict` si des caméras **qui enregistrent** l'utilisent
  encore (celles de `used_by`) ; une caméra qui n'enregistre pas et le
  nomme encore perd simplement ce nom (son prochain enregistrement prend le
  point par défaut), sauf une caméra de `config.toml` (409 `read_only`). Les
  fichiers déjà enregistrés ne sont jamais supprimés.
- Persistance : `storage.ui.toml` à côté de `config.toml` (écriture atomique).

**Rétention** (`retention_days`, `max_size_gb`, `null` = illimité) :
appliquée 30 s après le démarrage puis toutes les 10 minutes, par point de
stockage. Supprime les segments terminés les plus anciens (âge lu dans le nom
du fichier) ; les segments en cours (`.mp4.part`) ne sont jamais touchés.

**Réserve d'espace** (`min_free_gb`, `null` = aucune) : contrôlée chaque minute
et après chaque erreur d'écriture ; si l'espace libre du système de fichiers
passe en dessous, les segments terminés les plus anciens de ce point de
stockage sont supprimés (toutes caméras).

**S3 et SFTP** (`kind` `s3` ou `sftp`) : le corps de `POST` / `PUT` ajoute
`"remote": { "type": "s3", "endpoint", "region", "bucket", "prefix",
"access_key_id", "secret_access_key" }` ou `{ "type": "sftp", "host", "port",
"username", "password" | "private_key", "remote_dir", "host_key" }` ; un secret
absent est conservé. `path` est alors le dossier d'attente local
(`<data_dir>/outbox/<id>` s'il est vide). Les réponses donnent `remote` sans
aucun secret (`has_secret`, `has_password`) et `upload` : `{ "pending",
"uploaded", "uploaded_bytes", "last_upload_ms", "error", "host_key" }`. Les
segments terminés sont envoyés vers `<prefix>/<caméra>/<jour>/<fichier>` puis
supprimés du dossier d'attente ; nouvel essai après 5 s, puis jusqu'à 5 min.
SFTP : clé du serveur comparée à `host_key`, sinon retenue à la première
connexion (fichier `.rustnvr-known-host` du dossier d'attente) et exigée
ensuite. `storage.ui.toml` est écrit en 0600 (il contient les secrets).

**Panne du NAS** : une caméra est contrôlée à chaque nouveau segment. Si son
point de stockage est indisponible et qu'elle n'enregistre pas aussi en
local, elle écrit sur le disque local en attendant (avertissement dans le
journal), puis revient au NAS dès qu'il est de nouveau disponible. Le segment
en cours au moment de la panne est perdu.

### `PUT /api/v1/detection/pause`

Corps `{ "paused": true }` : met la détection de mouvement en pause sur toutes
les caméras (aucune image analysée, réglages de chaque caméra inchangés), ou
la reprend (`false`) ; répond `{ "paused": … }`. Gardé au redémarrage (fichier
`detection-paused` du dossier de données). Aussi par MQTT (`<p>/detection/set`,
interrupteur Home Assistant « Détection (toutes les caméras) »). Visible dans
`motion.paused` de chaque caméra. Administrateur seulement.

### `POST /api/v1/cameras/{id}/events`

Corps `{ "seconds": 30 }` (1 à 3600, 30 par défaut) : démarre un événement
manuel sur la caméra, comme `<p>/<caméra>/event/create` en MQTT (mêmes
bornes, même enregistrement) ; répond `201 { "id": "…" }`, l'identifiant de
l'événement. 400 si la caméra n'est pas en ligne ou si la durée est hors
bornes, 404 pour une caméra inconnue. Administrateur seulement ; noté au
journal d'activité.

### `PUT /api/v1/cameras/{id}/audio`

Corps `{ "enabled": false }` : enregistre le son de la caméra, ou non, et
renvoie la caméra. Coupé, le son disparaît aussitôt des enregistrements ;
rétabli, il revient à la prochaine image clé (nouveau segment). Si le flux
avait été ouvert sans le son, la caméra se reconnecte (quelques secondes sans
enregistrement). 409 `read_only` pour une caméra de `config.toml`
(`record = { audio = … }` dans ce fichier).

Dans `GET /cameras` : `record_audio` (réglage) et `audio` (son reçu de la
caméra, par exemple `"mp4a.40.2 16000 Hz"`, ou `"opus 48000 Hz"` pour un son
G.711 converti, ou `null` hors ligne ou sans son enregistrable).

### `GET /api/v1/cameras/{id}/device`

La fiche de la caméra, lue par ONVIF (`GetDeviceInformation`) :
`{ "manufacturer": "EZVIZ", "model": "CS-C6N", "firmware": "V5.3.0",
"serial": "Q12345678", "hardware": "88" }` (`null` : non donné par la
caméra). Lue au démarrage pour chaque caméra dont le port ONVIF est réglé,
puis gardée ; `?refresh=1` la relit. 400 avec la raison sans port ONVIF ou
sans réponse ONVIF. La fiche sert aussi à Home Assistant : fabricant, modèle,
firmware (`sw_version`) et numéro de série de l'appareil de la caméra, à la
place de « RustNVR / Caméra ».

### `GET /api/v1/cameras/{id}/photo`

La photo que donne la caméra elle-même par ONVIF (`GetSnapshotUri` de
chaque profil, téléchargée en HTTP Digest ou Basic avec les identifiants
ONVIF ; la plus grande est gardée, car certaines caméras donnent la petite
d'abord ou la même pour tous les profils), masques appliqués, à la largeur
`?width=` (`1280`, `1920` ou `0` pour la taille d'origine ; absent : le
`camera_photo_width` de la caméra) : `image/jpeg`, jamais
mise en cache. C'est le bouton « Essayer » de `camera_photo` (onglet
Détection) ; l'adresse de la photo est relue à chaque appel. 400 avec la
raison sinon (pas de port ONVIF, « la caméra ne donne pas de photo en ONVIF
(GetSnapshotUri) », refus des identifiants, délai dépassé, réponse qui n'est
pas un JPEG) ; 404 pour une caméra inconnue.

### `POST /api/v1/cameras/{id}/reboot`

Redémarre la caméra elle-même par ONVIF (`SystemReboot`) : réponse
`{ "message": "Rebooting in 30 seconds" }` (ce que dit la caméra, parfois
vide). Seulement pour une caméra dont le port ONVIF est réglé (`ptz: true`) ;
il faut un compte administrateur de la caméra. 400 avec la raison sinon
(« la caméra refuse le redémarrage : il faut un compte administrateur de la
caméra », pas de port ONVIF, pas de réponse ONVIF). Administrateur ; aussi
par MQTT (`<p>/<caméra>/reboot`, bouton « Redémarrer la caméra »).

### `PUT /api/v1/cameras/{id}/pause`

Corps `{ "paused": true }` : met la caméra en pause, ou la reprend
(`false`), et renvoie la caméra. En pause, elle est arrêtée comme une caméra
désactivée : ni connexion, ni enregistrement, ni détection, ni direct, ni
republication ; `paused: true`, `status: "paused"`. La pause n'est **jamais
enregistrée** : elle dure jusqu'à la reprise ou jusqu'au redémarrage de
RustNVR. Vaut aussi pour les caméras de `config.toml`. Une caméra désactivée
dans sa configuration (`enabled: false`) reste arrêtée une fois reprise.
Administrateur ; aussi par MQTT (`<p>/<caméra>/active/set`, entité « Caméra
active »). 404 pour une caméra inconnue.

### `GET /api/v1/cameras/{id}/ptz` · `POST …/ptz/move` · `POST …/ptz/stop` · presets

Pilotage d'une caméra motorisée en **ONVIF PTZ** (capacité `ptz`, caméras
avec `ptz: true`). RustNVR trouve le service PTZ annoncé par
`GetCapabilities` et le premier profil média qui a une configuration PTZ, avec
les identifiants ONVIF (ceux du flux principal par défaut) ; la session est
gardée, et rouverte si la caméra ne répond plus ou si ses réglages changent.
Lire est permis à tous les comptes ; bouger et changer les positions sont des
écritures, **réservées aux administrateurs**.

- `GET …/ptz` → `{ "presets": [{ "token": "1", "name": "Portail" }] }` :
  les positions enregistrées sur la caméra (`GetPresets`). 400 si aucun
  port ONVIF n'est réglé, si la caméra ne répond pas en ONVIF ou refuse les
  identifiants (le message le dit) ; 404 caméra inconnue, ou caméra qui
  répond en ONVIF sans annoncer de PTZ (caméra fixe, sonnette) : l'interface
  n'affiche alors pas le panneau de pilotage.
- `POST …/ptz/move` `{ "pan": 0.5, "tilt": 0, "zoom": 0 }` : déplacement
  continu (`ContinuousMove`), vitesses de -1 à 1 (pan : droite > 0 ; tilt :
  haut > 0 ; zoom : avant > 0 ; absentes : 0 ; au-delà : ramenées à ±1),
  jusqu'à `stop`, ou **10 s au plus** (`Timeout` envoyé à la caméra, au cas où
  l'arrêt ne viendrait jamais). 204.
- `POST …/ptz/stop` : arrêt (pan, tilt et zoom). 204.
- `POST …/ptz/presets` `{ "name": "Terrasse" }` : la position actuelle,
  enregistrée sous ce nom (1 à 64 caractères). 204.
- `POST …/ptz/presets/{token}/goto` : aller à une position. 204.
- `DELETE …/ptz/presets/{token}` : supprimer une position. 204.

Les noms des positions sont aussi proposés à Home Assistant (sélecteur MQTT,
voir `docs/MQTT.md`), lus au démarrage et après chaque changement.

### `GET /api/v1/webhooks` · `PUT /api/v1/webhooks` · `POST /api/v1/webhooks/test`

Adresses appelées (HTTP POST) sur les événements : en JSON, ou en message
Discord, notification ntfy ou message Telegram.
Réservé aux administrateurs, lecture comprise (les adresses portent souvent un
jeton). Avec un jeton d'API en lecture seule, `GET` masque les secrets :
`url` garde seulement le schéma et l'hôte (`https://discord.com/•••`), `token`
vaut `•••` et `kind` est toujours donné. Écrits dans `webhooks.ui.toml` (0600), qui remplace `[[webhooks]]` de
`config.toml` ; appliqués sans redémarrage. 20 au plus.

```json
[{ "name": "n8n", "url": "https://n8n.maison/webhook/abc", "kind": "json", "enabled": true,
   "cameras": [], "objects": ["person"], "events": ["motion", "objects", "end"], "image": true },
 { "name": "Téléphone", "url": "https://ntfy.sh/maison-a7k2p9", "kind": "ntfy", "token": "tk_…", … },
 { "name": "Telegram", "url": "", "kind": "telegram", "token": "123456789:AAH…", "chat_id": "-1001234567890", … }]
```

- `kind` : `json` (le JSON ci-dessous), `discord`, `ntfy` ou `telegram`.
  Toujours renvoyé par `GET` ; absent d'un webhook enregistré avant (ou
  envoyé sans), il vaut `discord` pour une adresse Discord, `json` sinon.
  `discord` exige une adresse Discord. `ntfy` : `url` est le sujet
  (`https://ntfy.sh/<sujet>` ou un serveur ntfy à soi), `token` un jeton
  d'accès facultatif (`Authorization: Bearer`). `telegram` : `url` inutilisée,
  `token` le jeton du bot (`123456789:AA…`, donné par @BotFather) et
  `chat_id` la conversation (un nombre, négatif pour un groupe, ou
  `@canal`) ; 400 sinon. `token` est un secret, comme l'adresse : jamais
  écrit dans le journal (le journal nomme `api.telegram.org` pour Telegram).

- `events` : `motion` (une fois l'image de l'événement prise, ≈ 1 s après le
  début), `objects` (objets reconnus, image avec les cadres), `end` (fin, sans
  image), `crossing` (ligne de passage franchie), `storage` (point de
  stockage inutilisable, puis rétabli ; ni caméras ni objets ne le filtrent)
  et `camera` (flux principal d'une caméra coupé depuis **1 minute**, puis de
  nouveau en ligne ; une reconnexion plus courte n'est pas annoncée, et le
  retour ne l'est qu'après une annonce « hors ligne » ; filtré par
  `cameras`, pas par `objects`) et `recording` (l'enregistrement d'une
  caméra échoue : disque plein, erreur d'écriture… ; seule la première
  erreur est annoncée, RustNVR réessayant seul, puis le retour au premier
  segment de nouveau écrit, donc jusqu'à une durée de segment plus tard ;
  filtré par `cameras`, pas par `objects`), et `ai` (la reconnaissance
  d'objets a échoué **3 fois de suite**, puis remarche ; ni caméras ni objets
  ne le filtrent), et `clip` (webhooks JSON seulement : le clip de
  l'événement terminé est prêt, voir `GET /api/v1/mqtt`, champ `clips` ;
  filtré par `cameras` et `objects`), et `timelapse` (webhooks JSON
  seulement, depuis la 2026.12.02 : une vidéo d'un time-lapse au choix est
  prête, voir `/cameras/{id}/timelapse-rules` ; filtré par `cameras`). `camera` annonce aussi l'image figée ou masquée d'une
  caméra dont le flux arrive encore (corps `"type": "picture"`). Par défaut
  `motion` et `objects`.
- `messages` (facultatif, Discord, ntfy et Telegram ; le JSON ne change
  jamais) : par type d'appel, `{ "title", "text", "priority", "silent" }`,
  par exemple `"messages": { "objects": { "title": "{objet} devant
  {camera}", "priority": 5 } }`. Un titre ou un texte absent ou vide garde
  le message habituel ; 500 caractères au plus. Variables : `{camera}`,
  `{heure}`, `{date}` (heure locale du serveur) partout ; événements
  `{objet}`, `{objets}` (avec la plaque lue : « Voiture 92 % (AB123CD) »),
  `{plaque}` (plaques lues), `{zones}`, `{duree}` (fin) ; passages `{ligne}`,
  `{sens}`, `{compte}`, `{objet}` ; stockage `{stockage}`, `{etat}`
  (« dégradé » / « rétabli »), `{erreur}` ; caméra `{etat}` (« hors ligne » /
  « rétablie »), `{erreur}`, `{duree}` ; enregistrement `{etat}` (« en
  erreur » / « rétabli »), `{erreur}`, `{echecs}`, `{duree}`. `{durée}`,
  `{échecs}` et `{caméra}` sont aussi compris ; une variable inconnue reste
  telle quelle. `priority` : priorité ntfy de 1 à 5 (absente : haute pour
  une panne, celle de ntfy sinon) ; `silent` : Telegram sans son
  (`disable_notification`).
- `cooldown_minutes` (facultatif, 0 à 1 440, 0 par défaut) : au plus un
  événement appelé par caméra pendant ce délai. Le premier passe avec tous
  ses appels (`motion`, `objects`, `end`), les suivants sont sautés en
  entier ; les passages de ligne ont leur propre délai ; `storage`,
  `camera` et `recording` ne sont jamais retenus.
- `clip` (facultatif, `false` par défaut ; Discord, ntfy et Telegram) : une
  courte vidéo de chaque événement appelé est envoyée en plus, dans un second
  message, une fois son enregistrement fini (le segment se ferme : environ
  une minute après, 5 minutes au plus d'attente). De 2 s avant le début à la
  fin de l'événement, entre 5 et 13 s après le début ; H.264 de 480 lignes au
  plus, son AAC, masques de confidentialité incrustés, 9 Mo au plus (sinon pas
  envoyé). Discord : pièce jointe `evenement.mp4` ; ntfy : pièce jointe ;
  Telegram : `sendVideo`. Une vidéo à la fois est convertie. Pas de vidéo pour
  le JSON de RustNVR.
- `journeys` (facultatif, `false` par défaut) : regroupe les trajets entre
  caméras (`/journeys/settings`). La première caméra d'un trajet est appelée
  comme d'habitude ; les suivantes ne le sont plus (ni `motion` arrivé
  après leurs objets, ni `objects`, ni `end`, ni vidéo) ; à la fin du trajet,
  un seul appel le résume — pour Discord, ntfy et Telegram un message
  « 🚶 Trajet · Personne », le parcours, l'heure, le sens et la durée, avec la
  vidéo du trajet si `clip` (sinon le message seul) ; pour le JSON
  `{ "type": "journey", "journey": { "id", "label", "direction", "start_ms",
  "end_ms", "cameras": [{ "camera", "camera_name", "event", "start_ms",
  "end_ms" }] } }`. Avec `clip`, la vidéo de la première caméra attend la fin
  du délai de ses flèches (plus 15 s) : si un trajet commence, elle est
  remplacée par celle du trajet. Vidéo du trajet : les caméras à la suite
  (2 s avant la première, la suivante dès qu'elle voit l'objet, 2 s après la
  dernière ; 20 s au plus chacune, 60 s en tout), 960×540, 15 images/s, avec
  le son des caméras qui en ont (un silence pendant les autres), bandeau « caméra · heure » incrusté (sans bandeau si FFmpeg n'a pas de
  police), masques compris. Le résumé suit les filtres `cameras` (une des
  caméras du trajet), `objects`, `schedule` (heure de début) et demande
  `objects` dans `events` ; `cooldown_minutes` ne le retient pas. Un
  `motion` qui arrive avant les objets d'une caméra suivante passe encore :
  l'option sert surtout aux appels `objects`.
- `schedule` (facultatif, vide par défaut : tout le temps) : plages où les
  détections sont appelées (`motion`, `objects`, `end`, `crossing`), même
  forme que le `schedule` d'une caméra (voir `/cameras/{id}/motion`). Un
  événement suit la plage de son heure de début (envoyé en entier ou pas du
  tout) ; `storage`, `camera` et `recording` passent toujours.
- `cameras` vide : toutes ; `objects` vide : tous les événements. Avec des
  objets, les appels `motion` sont sautés, `objects` / `end` n'ont lieu que
  si l'un de ces objets a été reconnu, et `crossing` seulement pour un passage
  vérifié avec l'un d'eux (ligne limitée à des objets, voir `lines`).
- Corps d'un passage : `{ "type": "crossing", "camera", "camera_name",
  "crossing": { "line", "direction": "forward" | "backward", "at_ms",
  "today", "object": "person" | null }, "image", "rustnvr" }` ; l'image (si
  prise) est celle analysée, l'objet encadré. D'un point de stockage :
  `{ "type": "storage", "storage": { "destination", "name", "available",
  "problem", "at_ms" }, "rustnvr" }`. Discord : « Personne · Portail ·
  Jardin » (ou « Passage · … ») avec le sens et le compte du jour ;
  « Stockage dégradé · NAS » avec la raison, puis « Stockage rétabli · NAS ».
  D'une caméra : `{ "type": "camera", "camera", "camera_name",
  "camera_state": { "online", "at_ms", "offline_ms", "error" }, "rustnvr" }`
  (`offline_ms` : durée sans image ; `error` : dernière erreur de connexion,
  sans identifiants). Discord : « Caméra hors ligne · Garage » avec la durée
  et l'erreur, puis « Caméra rétablie · Garage » avec la durée de la coupure.
  D'un enregistrement : `{ "type": "recording", "camera", "camera_name",
  "recording": { "ok", "at_ms", "error", "errors", "failed_ms" }, "rustnvr" }`
  (`ok` : `false` à l'échec, avec `error` ; `true` au retour, avec `errors`,
  le nombre d'échecs, et `failed_ms`, la durée depuis le premier). Discord :
  « Erreur d'enregistrement · Garage » avec l'erreur, puis « Enregistrement
  rétabli · Garage ».
  De l'image d'une caméra : `{ "type": "picture", "camera", "camera_name",
  "picture": { "ok", "problem": "frozen" | "covered" | null, "at_ms" },
  "rustnvr" }`. Discord : « Image figée · Garage » ou « Image masquée ·
  Garage », puis « Image rétablie · Garage » ; message personnalisé : celui
  de `camera`, `{etat}` valant « figée », « masquée » ou « rétablie ».
  De l'IA : `{ "type": "ai", "ai": { "ok", "at_ms", "error", "failures",
  "failed_ms" }, "rustnvr" }` (`ok` : `false` à la panne, avec l'erreur et
  le nombre d'échecs de suite ; `true` au retour, avec `failed_ms` depuis le
  premier échec). Discord : « IA en panne » puis « IA rétablie » ;
  variables `{etat}`, `{erreur}`, `{echecs}`, `{duree}`. Les essais des
  réglages (`/ai/test`, `/ai/probe`) ne comptent pas.
  Du clip d'un événement (`clip`, JSON seulement) : le corps des événements
  ci-dessous sans `image`, avec `"type": "clip"`, `"clip_url"` (adresse du
  MP4, absolue si `clips.base_url` est réglée) et `"clip_bytes"`.
  D'un time-lapse (`timelapse`, JSON seulement ; le quotidien aussi depuis
  la 2026.12.02, avec `"rule": ""` et `"rule_name": "Quotidien"`) : `{ "type":
  "timelapse", "camera", "camera_name", "rule", "rule_name", "video" (la
  période), "path" (adresse dans l'API, avec compte), "url" (copie sans
  compte dans `/api/v1/clips/`, seulement avec les clips des événements ;
  sinon `null`), "bytes" }`.
- Corps envoyé : `{ "type", "camera", "camera_name", "event": { "id", "kind",
  "start_ms", "end_ms", "score", "zones", "objects" }, "image":
  "data:image/jpeg;base64,…" | null, "rustnvr" }`.
- Adresse Discord (`https://discord.com/api/webhooks/…`, aussi
  `discordapp.com`, `ptb.` et `canary.`) : à la place de ce JSON, que Discord
  refuse, un message Discord. Il contient un embed (titre « Mouvement ·
  Jardin », « Événement manuel · Jardin », « Personne · Jardin » ou « Fin de
  l'événement · Jardin », objets
  et scores, zones, durée, heure de l'événement, numéro). L'image est envoyée
  en pièce jointe (`multipart/form-data`, champs `payload_json` et
  `files[0]` = `evenement.jpg`) et affichée dans l'embed. Ce même message
  (titre, texte) sert à ntfy et à Telegram, pour tous les types d'appel :
- ntfy : `POST <sujet>?title=…` (titre et réglages dans l'adresse, qui
  accepte l'UTF-8 contrairement aux en-têtes), le texte en corps ; avec
  l'image, l'image en corps (pièce jointe `evenement.jpg`) et le texte dans
  `message=`. Échec ou panne (stockage, caméra, enregistrement) :
  `tags=rotating_light&priority=high` ; retour à la normale :
  `tags=white_check_mark`. Pareil pour l'image d'une caméra et l'IA.
- Telegram : `sendMessage` (`parse_mode` HTML, titre en gras, puis le texte)
  ou, avec l'image, `sendPhoto` (`multipart/form-data`, la photo et ce texte
  en légende, coupée à 1 024 caractères).
- Une réponse en erreur est rapportée avec sa raison quand le serveur en
  donne une (champ `message` d'une réponse JSON, `description` pour
  Telegram, `error` pour ntfy, ou début du texte, 160 caractères au plus) :
  `"réponse 400 : Cannot send an empty message"`.
- Chaque webhook a sa propre file (50 appels) et son propre envoi : une
  adresse lente ou injoignable ne retarde ni RustNVR ni les autres. Délai de
  10 s, un nouvel essai après 5 s, puis un avertissement dans le journal avec
  le seul nom de la machine (jamais le chemin ni le jeton).
- `POST /test` prend un webhook et l'appelle une fois avec `"type": "test"` :
  `{ "status": 204, "ms": 3, "error": null }` ou `{ "status": null, "error":
  "connexion impossible" }`.

### `POST /api/v1/backup` · `POST /api/v1/backup/inspect` · `POST /api/v1/backup/restore`

Sauvegarde de la configuration, réservée aux administrateurs (elle contient
tous les mots de passe). Contenu : le fichier de configuration, les fichiers
écrits par l'interface (`cameras.ui.toml`, `storage.ui.toml`,
`settings.ui.toml`, `mqtt.ui.toml`, `ai.ui.toml`, `webhooks.ui.toml`,
`updates.ui.toml`, `backup.ui.toml`), les réglages de détection de chaque caméra (zones,
lignes, masques) et, depuis la 2026.11.10, les réglages gardés dans la base
pour tous les appareils : le mur (`/wall`) et les flèches des trajets
(`/journeys/settings`). Ni enregistrements, ni événements, ni comptes. Une
sauvegarde plus ancienne s'ouvre toujours (sans ces deux réglages).

- `POST /backup` `{ "passphrase": "…" }` (8 caractères au moins) : le fichier
  `rustnvr-config-AAAAMMJJ-HHMM.rnvrbak`, entièrement chiffré (clé tirée de la
  phrase par Argon2id, ChaCha20-Poly1305). 400 si la phrase est trop courte.
- `POST /backup/inspect` `{ "data": "<fichier en base64>", "passphrase" }` :
  `{ "created_ms", "rustnvr", "files": [{ "name", "state": "same" | "changed"
  | "new" | "not_in_backup", "problem": null }], "cameras": [{ "id", "name"
  }], "motion": ["jardin"], "wall": true, "journeys": 4, "problems": [] }`.
  `wall` : le réglage du mur y est ; `journeys` : nombre de flèches des
  trajets. `cameras` : les caméras une
  fois tout restauré ; `problems` : pourquoi la configuration ne se
  chargerait pas si tout était restauré (elle est chargée à l'essai dans un
  dossier temporaire) ; `files[].problem` : pourquoi elle ne se chargerait
  pas en restaurant ce seul fichier. Sauvegarde d'une autre installation :
  dans `ai.ui.toml`, un modèle `.onnx` introuvable mais présent sous le même
  nom dans `<data_dir>/models` est pris là (Docker `/data/…` → LXC
  `/var/lib/rustnvr/…`). `config.toml` est propre à chaque installation
  (dossiers, port) : l'interface ne le coche pas d'office.
  400 : phrase incorrecte, fichier abîmé ou pas une sauvegarde.
- `POST /backup/restore` `{ "data", "passphrase", "files": ["webhooks.ui.toml"],
  "motion": true }` : écrit les fichiers choisis (de façon atomique, 0600)
  après avoir vérifié que la configuration résultante se charge et, si
  `motion`, ce qu'elle garde de la base : réglages de détection, mur et
  flèches des trajets. `{ "files": [...], "motion": 2, "wall": true,
  "journeys": 4, "restart_needed": true }`. Pris en compte au **redémarrage** de RustNVR ;
  d'ici là `GET /system` renvoie `config_restored: true` (bandeau de
  l'interface). Un fichier absent de la sauvegarde n'est jamais supprimé.

### `GET /api/v1/backup/auto` · `PUT /api/v1/backup/auto` · `POST /api/v1/backup/auto/run`

Sauvegardes automatiques (administrateurs) : la sauvegarde de `POST /backup`,
faite toute seule dans le dossier `.rustnvr-backups` d'une destination de
stockage (`local` ou un partage ; pas S3/SFTP, dont le dossier n'est qu'une
file d'envoi). Réglages dans `backup.ui.toml`, à côté du fichier de
configuration (0600, avec la phrase secrète ; compris dans les
sauvegardes). Vérifié 2 min après le démarrage puis toutes les heures : une
sauvegarde est faite quand la dernière du dossier a `every_days` jours
(une heure de marge). Un partage qui n'est pas monté, en lecture seule ou
qui ne répond pas en 60 s n'est jamais remplacé par le disque local :
l'essai échoue et se refait l'heure suivante (le journal ne le répète pas).

```json
{ "enabled": true, "destination": "nas", "every_days": 7, "keep": 4,
  "has_passphrase": true, "folder": "/mnt/nas/rustnvr/.rustnvr-backups",
  "folder_problem": null,
  "backups": [{ "name": "rustnvr-config-20261121-153000.rnvrbak", "bytes": 5321,
                "created_ms": 1795361400000 }],
  "last": { "at_ms": 1795361400000, "file": "rustnvr-config-20261121-153000.rnvrbak",
            "error": null },
  "next_ms": 1795966200000 }
```

- `backups` : les fichiers `rustnvr-config-AAAAMMJJ-HHMMSS.rnvrbak` du
  dossier, les plus récents d'abord ; au-delà de `keep`, les plus anciens
  sont supprimés après chaque nouvelle sauvegarde. `last` : dernier essai
  depuis le démarrage. `next_ms` : échéance (maintenant s'il n'y en a pas
  encore), quand `enabled`.
- `PUT` `{ "enabled", "destination", "every_days", "keep", "passphrase" }` :
  `every_days` de 1 à 30, `keep` de 1 à 52, `passphrase` (8 caractères au
  moins) obligatoire la première fois pour activer, absente ou vide : celle
  enregistrée est gardée. 400 sinon, ou pour une destination inconnue ou
  distante. Renvoie la vue ci-dessus.
- `POST /run` : en fait une tout de suite avec les réglages enregistrés,
  même désactivés : `{ "at_ms", "file", "error": null }`, 400 avec la raison
  si elle échoue.

### `GET /api/v1/updates` · `PUT /api/v1/updates` · `POST /api/v1/updates/check` · `POST /api/v1/updates/install`

Nouvelles versions : la dernière publication (« release ») du dépôt surveillé
est comparée à la version en cours, au démarrage (30 s après) puis toutes les
12 heures. La vérification ne télécharge rien. Le dépôt est le dépôt officiel
(`https://github.com/Guiyomee/RustNVR`) sauf si `config.toml` en donne un
autre (`[updates] repository`, Gitea, Forgejo ou GitHub) ; `repository` vaut
`null` quand la vérification est désactivée.

```json
{ "current": "2026.11.1", "repository": "https://gitea.example.org/owner/RustNVR",
  "latest": "v2026.12.01", "available": true, "name": "RustNVR 2026.12.01",
  "notes": "## Nouveautés\n- …", "url": "https://gitea.example.org/owner/RustNVR/releases/tag/v2026.12.01",
  "published_at": "2026-12-01T17:00:00Z", "checked_at_ms": 1793726203661,
  "error": null, "install": "systemd", "can_install": true,
  "install_state": { "state": "done", "version": "v2026.12.01", "at_ms": 1793730000000, "message": null } }
```

- `latest` : étiquette (`tag_name`) de la dernière publication ; `null` si le
  dépôt n'en a aucune (sans erreur). Comparaison numérique (`v2026.12.01` >
  `v2026.11.02`, un zéro en tête ne compte pas, une version finale passe devant ses `-rc`).
- `notes` : texte Markdown de la publication, affiché tel quel (jamais
  interprété comme HTML) ; 20 000 caractères au plus.
- `install` : `docker` (fichier `/.dockerenv`), `systemd` (variable
  `INVOCATION_ID`) ou `other`, pour la procédure affichée.
- `error` : dépôt injoignable, accès refusé (dépôt privé : jeton par
  `[updates] token_env`), réponse illisible.
- `PUT` (administrateur) : `{ "check": true }` active la vérification,
  `{ "check": false }` la coupe ; écrit dans `updates.ui.toml` (0600), puis
  vérification immédiate. `POST /check` (administrateur) vérifie tout de suite.
- `GET /system` porte `update_available` (version publiée plus récente, ou
  `null`), pour le bandeau de l'interface.
- `can_install` : une mise à jour peut être demandée d'ici (service systemd
  installé par `install.sh`, avec son unité `rustnvr-update.path` ; jamais
  sous Docker).
- `POST /install` (administrateur) : `{ "version": "v2026.12.01" }` (une
  étiquette `v` suivie de trois nombres, 400 sinon) → 202 et l'état. RustNVR,
  qui tourne sans droits root, écrit seulement cette version dans
  `/var/lib/rustnvr/update-request` ; l'unité root `rustnvr-update.path` lance
  alors `rustnvr-update --from-request`, qui ne lit que l'étiquette, télécharge
  sur le serveur de `/var/lib/rustnvr-update/update.conf` (dossier de root ;
  `/etc/rustnvr/update.conf` avant la 2026.12.02-rc.3), vérifie le SHA-256, installe et
  redémarre RustNVR. 400 si `can_install` est faux, 409 si une mise à jour est
  déjà demandée ou en cours (depuis moins de 15 min).
- `install_state` : la dernière mise à jour demandée d'ici, lue dans
  `/var/lib/rustnvr-update/` (dossier root que RustNVR peut seulement lire) :
  `state` = `requested`, `running`, `done` ou `failed` ; `message` : fin du
  journal d'un échec.

### `GET /api/v1/logs?since=&level=&camera=&limit=`

Derniers messages du journal (les 2 000 derniers depuis le démarrage, gardés
en mémoire), réservés aux administrateurs (403 pour un lecteur). Ce sont les
messages de la console, avec le même filtre (`RUST_LOG`) : jamais de mot de
passe ni d'URL complète de caméra.

```json
{ "entries": [ { "seq": 42, "time_ms": 1793713034100, "level": "warn", "target": "rustnvr_stream::supervisor",
                 "camera": "entree", "message": "stream unavailable attempt=2 retry_in_ms=1966 error=…" } ],
  "last_seq": 42 }
```

- `since` : seulement les messages de `seq` supérieur (lecture incrémentale :
  repasser `last_seq`) ;
- `level` : niveau le moins grave montré, `error`, `warn`, `info` (défaut),
  `debug`, `trace` ;
- `camera` : messages d'une caméra (déduite du message ou de son contexte) ;
- `limit` : les derniers messages au plus (500 par défaut, 2 000 au plus).

### `GET /api/v1/ai` · `PUT /api/v1/ai` · `POST /api/v1/ai/test?camera=…` · `POST /api/v1/ai/probe` · `POST /api/v1/ai/models/{id}`

`POST /ai/probe` (administrateur) : `{ "url": "http://127.0.0.1:32168",
"api_key_env": null }` → vérifie un serveur CodeProject.AI / DeepStack **sans
rien enregistrer**, en lui faisant analyser une mire 320×240 intégrée au
programme (délai 30 s, le premier appel pouvant charger le modèle).
Réponse : `{ "ok": true, "ms": 950, "device": "CPU", "error": null }`, ou
`ok: false` avec la raison en français et ce qu'il faut vérifier (serveur
injoignable, autre chose qu'un serveur de reconnaissance sur ce port, 404 sans
module de détection, détection en échec, délai dépassé, variable de clé
d'API absente). 400 si l'adresse ne commence pas par `http://` ou `https://`.

Réglages de la reconnaissance d'objets (section `[ai]`), modifiables depuis
l'interface et appliqués sans redémarrage :

```json
{ "settings": { "provider": { "type": "onnx", "model": "/var/lib/rustnvr/models/yolox_nano.onnx" },
                "min_score": 0.5, "labels": ["person", "car"], "timeout_seconds": 10,
                "max_pictures": 5, "interval_seconds": 3, "watch_seconds": 30,
                "night": { "min_score": 0.75, "when": "hours", "from": "20:00", "to": "07:00" } },
  "active": "onnx", "device": "CPU", "error": null, "failures": 0, "failure": null,
  "openvino": { "id": "openvino", "bytes": 236561903, "downloaded": false, "…": "…" },
  "intel_chip": { "pci_id": "8086:1912", "branch": "legacy", "usable": true,
                  "driver": "missing", "opencl_loader": true },
  "device_restart_needed": false,
  "onnx_available": true, "detection_ready": true, "managed": true,
  "models": [{ "id": "yolox_nano", "name": "YOLOX-nano", "bytes": 3659407, "license": "Apache-2.0", "hint": "Le plus léger : …",
              "path": "/var/lib/rustnvr/recordings/.rustnvr/models/yolox_nano.onnx", "downloaded": false }],
  "plate_models": [{ "id": "plate_detector", "name": "Plaques : détecteur YOLOv9-t 384", "bytes": 7771218, "…": "…" },
                   { "id": "plate_reader", "name": "Plaques : lecteur CCT-S v2", "bytes": 5262230, "…": "…" }],
  "edgetpu_available": true,
  "edgetpu_models": [{ "id": "ssdlite_mobiledet_edgetpu", "name": "SSDLite MobileDet (Coral)", "bytes": 5371304, "…": "…" }],
  "edgetpu_runtime": "TensorFlow Lite 2.17.1 (/usr/local/lib/rustnvr/libtensorflowlite_c.so), libedgetpu … (/usr/local/lib/rustnvr/libedgetpu.so.1)",
  "edgetpu_runtime_error": null,
  "corals": [{ "bus": "usb", "path": "/dev/bus/usb/002/003", "accessible": true, "initialized": true }] }
```

- `failures` : analyses d'événements (et de passages) en échec de suite
  depuis le dernier succès, `failure` l'erreur de la dernière ; à 3, les
  webhooks `ai` le signalent.
- `night` (facultatif, `null` : aucun) : de `from` à `to` (heure locale du
  serveur, `HH:MM`, à cheval sur minuit quand `from` est plus tard), un objet
  doit atteindre `night.min_score` au lieu de `min_score`. Avec `when:
  "night_vision"` (`"hours"` par défaut), la nuit d'une caméra est le temps où
  elle filme en vision nocturne (`night` de la caméra) ; les heures servent
  tant que ce n'est pas encore mesuré, et pour le rejeu sur les images
  gardées.
- Fournisseur `onnx` : `accelerator` facultatif, `auto` (défaut : puce
  graphique Intel si possible, sinon processeur), `cpu` ou `openvino` ;
  absent des réglages renvoyés quand il vaut `auto`.
- `PUT` prend l'objet `settings` (sans `provider` : reconnaissance coupée ;
  `{"type":"deepstack_http","url":"…","api_key_env":"…"}` pour CodeProject.AI ;
  `{"type":"edgetpu","model":"…_edgetpu.tflite","device":"usb"}` pour un
  Google Coral, `device` facultatif : `usb`, `usb:0`, `pci`, `pci:0`, ou `cpu`
  pour le modèle sans `_edgetpu` sur le processeur ; absent : le premier
  Coral trouvé).
  Le fournisseur est démarré avant l'enregistrement : un modèle absent ou
  illisible est refusé (400) et les réglages en place restent actifs. Les
  réglages sont écrits dans `ai.ui.toml`, qui remplace `[ai]` de
  `config.toml` ; les capteurs « Personne » de Home Assistant sont annoncés ou
  retirés aussitôt.
- `POST /ai/test?camera=…` analyse une image actuelle de la caméra avec le
  fournisseur actif et renvoie `{ "ms", "device", "objects": [{ "label", "score", "bbox",
  "kept" }], "image": "data:image/jpeg;base64,…" }` ; `kept` indique si l'objet
  passe les filtres (confiance, `labels`, objets de la caméra). 400 si aucun
  fournisseur n'est actif.
- `device` : où les analyses tournent. Pour la reconnaissance intégrée,
  `CPU · ONNX Runtime`, `CPU · tract` ou `GPU Intel · OpenVINO` (voir
  docs/AI.md) ; pour le Coral, `Coral USB · Edge TPU`, `Coral PCIe · Edge
  TPU` ou `CPU · TensorFlow Lite` ; pour CodeProject.AI, le champ `inferenceDevice` de sa
  dernière réponse (`CPU`, `GPU`…), `null` avant la première analyse ou avec
  DeepStack, qui ne le donne pas.
- `provider.device` (fournisseur `onnx`, facultatif) : `"auto"` (défaut,
  absent du fichier : la puce graphique Intel avec OpenVINO dès qu'elle est
  prête, sinon le processeur) ou `"cpu"` (le processeur seulement).
  `"intel_gpu"`, des versions de test, est lu comme `"auto"`. Sans OpenVINO,
  sans puce visible ou sans pilote, le modèle tourne sur le processeur.
- `openvino_update` : OpenVINO ou le pilote d'Intel ont été téléchargés par
  une version plus ancienne de RustNVR ; ils servent toujours, et `POST
  /ai/models/openvino` prend les versions de celle-ci (`bytes` les compte).
- `openvino` (x86-64 avec l'IA intégrée ; `null` sinon) : comme une entrée de
  `models`, `id` `openvino`. `bytes` : ce qui reste à télécharger (OpenVINO,
  plus le pilote d'Intel quand la machine n'en a pas et que la puce est
  connue ; 0 une fois tout là) ; `downloaded` : tout est là. `POST
  /ai/models/openvino` télécharge ce qui manque dans `<data_dir>/openvino` et
  `<data_dir>/intel-gpu-driver`.
- `intel_chip` (`null` sans puce Intel visible) : `{ "pci_id": "8086:1912",
  "branch": "legacy" | "current" | null, "usable": true, "driver": "system" |
  "downloaded" | "missing", "opencl_loader": true }` : branche du pilote
  d'Intel qu'il faut (`null` : puce inconnue), RustNVR peut ouvrir
  `/dev/dri/renderD…`, d'où vient le pilote OpenCL, `libOpenCL.so.1` présent.
- `device_restart_needed` : la puce (ou la carte NVIDIA) est demandée et
  prête mais ne servira qu'au prochain démarrage (pilote tout juste
  téléchargé, ou autre bibliothèque ONNX Runtime déjà chargée).
- `cuda` (x86-64 avec l'IA intégrée ; `null` sinon) : comme une entrée de
  `models`, `id` `cuda` : ONNX Runtime GPU et les bibliothèques CUDA et cuDNN
  de NVIDIA (`bytes` : ≈ 1,5 Go à télécharger, 0 une fois là). `POST
  /ai/models/cuda` (administrateur) les télécharge dans `<data_dir>/cuda`
  (plusieurs minutes). En `"auto"`, une carte NVIDIA prête passe avant la
  puce Intel.
- `nvidia_card` (`null` sans carte NVIDIA visible) : `{ "usable": true,
  "driver": true }` : `/dev/nvidiactl` et `/dev/nvidia0` sont là, le pilote
  `libcuda.so.1` est trouvé.
- `cuda_update` : le paquet CUDA vient d'une version plus ancienne de
  RustNVR ; `POST /ai/models/cuda` prend le nouveau.
- `models` : les sept modèles YOLOX publiés, du plus léger au plus gros
  (`yolox_nano`, `yolox_tiny`, `yolox_s`, `yolox_m`, `yolox_l`,
  `yolox_darknet`, `yolox_x` ; `hint` : vitesse, mémoire et précision
  mesurées, voir docs/AI.md). Téléchargement abandonné au bout de 30 min.
  `POST /ai/models/{id}` (administrateur) télécharge un modèle de `models` dans
  `<data_dir>/models/` depuis sa publication officielle, vérifie sa taille et
  son empreinte SHA-256 avant de le garder (écrit à côté puis renommé), et
  renvoie l'entrée de `models` (`downloaded: true`). Rien n'est téléchargé si le
  bon fichier est déjà là. 404 pour un modèle inconnu, 500 avec la raison si le
  téléchargement échoue (pas d'accès à Internet, empreinte inattendue). Le
  modèle n'est utilisé qu'après un `PUT /ai` avec son `path`.
- Google Coral : `edgetpu_available` (fonction `edgetpu` compilée),
  `edgetpu_models` (modèles à télécharger par `POST /ai/models/{id}`, comme
  `models`), `edgetpu_runtime` (TensorFlow Lite et libedgetpu chargés, versions
  et chemins) ou `edgetpu_runtime_error` (pourquoi ils ne se chargent pas),
  `corals` : les Coral vus par le programme (`bus` `usb` ou `pci`, `path` du
  périphérique, `accessible` : le programme peut l'ouvrir, `initialized` : un
  Coral USB déjà démarré une fois, `18d1:9302` ; avant, `1a6e:089a`). Un
  Coral ne sert qu'à un utilisateur : à un `PUT` d'un Coral vers un Coral,
  l'ancien fournisseur termine ses images et le libère d'abord (et reprend si
  le nouveau ne démarre pas).
- `plates` (défaut `false`) : lit la plaque des véhicules reconnus (`car`,
  `truck`, `bus`, `motorcycle`) sur une image du flux principal, avec les
  deux modèles de `plate_models` (détecteur puis lecteur, à télécharger tous
  les deux par `POST /ai/models/{id}` : `plate_detector`, `plate_reader`) ;
  la plaque va dans `objects[].plate` de l'événement.
- `zoom` (défaut `true`) : quand ce qui bouge est petit et qu'aucun objet
  reconnu sur l'image entière ne le recouvre, un carré du flux principal autour du
  mouvement est analysé à son tour ; les cadres trouvés sont rendus en
  fractions de l'image entière et ajoutés aux autres. Une analyse de plus dans ce cas. Absent
  dans un `PUT` : `true`. Voir docs/AI.md.
- `known_plates` (facultatif, 500 au plus) : `[{ "plate": "AB-123-CD",
  "name": "Voiture de Paul" }]` ; une plaque lue égale (lettres et chiffres
  seulement, en majuscules) porte `objects[].plate_owner` = ce nom. 400 si
  une plaque n'a pas 2 à 16 lettres ou chiffres, figure deux fois, ou si un
  nom est vide ou dépasse 64 caractères. Sans les deux modèles,
  ou sans la fonction `onnx`, rien n'est lu (journal « plate reading
  unavailable »). Voir docs/AI.md.
- `keep_pictures` (défaut `false`) : chaque image analysée (images des
  événements et des passages de ligne vérifiés) est gardée avec ce qui y a
  été trouvé, rien compris, dans la destination par défaut :
  `<racine>/.captures/<caméra>/<AAAA-MM-JJ>/<heure UTC>-e<événement>-p<n>.jpg`
  (ou `-line-<ligne>.jpg`) et un `.json` à côté (`at_ms`, `event`, `picture`,
  `line`, `provider`, `ms`, `found`, `kept`). Le disque local quand la
  destination par défaut envoie ailleurs (S3/SFTP) ou ne répond pas. Les
  jours plus vieux que `retention_days` de cette destination sont effacés
  (vérifié chaque minute) ; pas de rétention : gardés.

### `GET /api/v1/ai/captures` · `GET /api/v1/ai/captures/{camera}/{day}[/{file}]` · `DELETE /api/v1/ai/captures/{camera}/{day}[/{file}]` · `POST /api/v1/ai/replay`

Images gardées par `keep_pictures` et rejeu de la reconnaissance dessus.

- `GET /ai/captures` : `[{ "camera", "day", "count", "bytes" }]`, le jour le
  plus récent d'abord. 400 dans les toutes premières secondes après le
  démarrage (stockage pas encore vérifié).
- `GET /ai/captures/{camera}/{day}` : les images du jour, dans l'ordre :
  `[{ "file", "at_ms", "event", "picture", "line", "provider", "ms", "found",
  "kept" }]` ; `…/{file}` : le JPEG. Les noms sont vérifiés (identifiant de
  caméra, `AAAA-MM-JJ`, nom de fichier sans `/`) : 400 sinon.
- `DELETE /ai/captures/{camera}/{day}` (administrateur) : `{ "deleted": 12 }` ;
  `…/{file}` : la seule image, avec son `.json` (`{ "deleted": 1 }`, 404 si
  elle n'existe pas).
- `POST /ai/replay` `{ "camera", "day", "file"? }` (administrateur) : analyse
  de nouveau les images du jour (200 au plus), ou la seule image `file` (404
  si elle n'existe pas ; page « Images » de l'interface), avec le fournisseur et les
  réglages actuels (score, objets, zones, lignes) :
  `{ "provider", "changed", "skipped", "pictures": [{ "before": {…comme
  ci-dessus}, "found", "kept", "ms", "changed" }] }`. `changed` : les objets
  qui comptent (`kept`) diffèrent de l'époque. Avec `plates`, `found` porte
  la plaque des véhicules (`plate`, `plate_owner`), lue sur l'image gardée.
  400 si aucun fournisseur n'est actif.

### `POST /api/v1/ai/captures/delete` · `POST /api/v1/ai/captures/delete/preview`

*(Depuis la 2026.12.02.)* Administrateur. Supprime d'un coup les images
gardées analysées dans `[from_ms, to_ms)` qui répondent à tous les filtres
donnés, avec leur `.json` (un dossier de jour vidé part aussi) ; les
événements et les vidéos restent. `…/preview` compte sans rien supprimer
(absent du journal d'activité).

Corps (champs facultatifs, inconnus refusés) :

```json
{ "camera": "jardin", "from_ms": null, "to_ms": 1796900000000,
  "kept": "none", "objects": null }
```

- `camera` : `null` pour toutes ; `from_ms` : `null` depuis la plus
  ancienne ; `to_ms` : `null` pour maintenant (400 si `to_ms <= from_ms`).
- `kept` : `none`, les images où rien n'a compté pour la caméra (le bruit) ;
  `some`, celles où un objet a compté ; `null`, les deux (400 pour une autre
  valeur).
- `objects` : les images où l'un de ces objets (`person`, `car`…) a compté.

Réponse : `{ "count": 812, "bytes": 52428800, "deleted": true }` (`count` et
`bytes`, `.json` compris : images prises ; `deleted` : `false` pour
`…/preview`).

### `GET /api/v1/cameras/{id}/motion` · `PUT /api/v1/cameras/{id}/motion`

Réglages de détection de mouvement d'une caméra (valeurs par défaut :
désactivée, sensibilité 50, aucune zone). Stockés dans la base SQLite ; ils
valent aussi pour les caméras de `config.toml`.

```json
{ "enabled": true, "sensitivity": 50,
  "zones": [ { "name": "Allée", "points": [[0.1, 0.5], [0.9, 0.5], [0.9, 1], [0.1, 1]], "sensitivity": 60 } ] }
```

- `sensitivity` : 1 (seuls les grands changements contrastés) à 100 (le
  moindre changement) ; sans zone, elle s'applique à toute l'image.
- `schedule` : plages où les mouvements et les passages comptent, 16 au
  plus, `{ "days": [1, 2, 3, 4, 5], "from": "08:00", "to": "18:00" }` —
  `days` de 1 (lundi) à 7 (dimanche), vide : tous les jours ; heures locales
  du serveur ; `to` plus tôt que `from` : jusqu'au lendemain (`22:00` →
  `06:00`, les jours cités sont ceux du début) ; égales : toute la journée.
  Vide (défaut) : tout le temps. En dehors des plages, un mouvement qui
  commence est ignoré jusqu'à sa fin (ni événement, ni notification, ni
  enregistrement d'une caméra « sur mouvement ») ; un passage aussi. Les
  événements manuels et l'enregistrement continu ne changent pas. Hors plage,
  la détection est arrêtée (aucun décodage) et reprend à la plage suivante
  (vérifié toutes les 30 s) ; `motion.off_schedule` vaut alors `true` dans
  `GET /cameras`.
- `objects` : objets à reconnaître pour cette caméra (IA optionnelle), parmi
  les `labels` de `[ai]` ; vide ou absent : tous.
- `mute_notifications` : `true` coupe les notifications (webhooks) de ses
  mouvements, objets et passages ; l'enregistrement, les événements et MQTT
  continuent, les pannes passent toujours. Absent : `false` (il n'est écrit
  que s'il vaut `true`). Le changer seul ne relance pas la détection. Aussi
  par MQTT (`<p>/<caméra>/notifications/set`, entité « Notifications »).
- `timelapse` : `true` fait chaque nuit le time-lapse de la veille (voir
  `/cameras/{id}/timelapses`). Absent : `false` (écrit seulement s'il vaut
  `true`). Indépendant de `enabled` ; le changer seul ne relance pas la
  détection.
- `timelapses` (depuis la 2026.12.02) : time-lapses au choix, 4 au plus,
  absent s'il n'y en a pas. Chacun : `id` (`[a-z0-9_-]`, 1 à 32, unique),
  `name`, `style` (`interval` : une image toutes les `every_s` secondes
  entre `from_min` et `to_min` ; `same_time` : une image par jour à
  `at_min` ; `action` : les moments avec un événement de détection, à ±1 s,
  entre `from_min` et `to_min`, une image toutes les `every_s` secondes au
  plus ; `full_day` : de minuit à minuit, une image toutes les `every_s`
  secondes, `from_min` et `to_min` ignorés), `from_min` / `to_min` /
  `at_min` (minutes après minuit, 0 à 1439 ;
  `from_min` = `to_min` : toute la journée ; `to_min` plus tôt : jusqu'au
  lendemain, rattaché au jour où il commence), `every_s` (1 à 86400, 60 par
  défaut), `period` (`day`, `week`, `month`, `quarter`, `half_year`,
  `year` ; pas `day` pour `same_time`), `keep_days` (1 à 3650, 30 par défaut), `height` (360, 480,
  720, 1080 ou 0 pour celle de la caméra ; 720 par défaut), `fps` (1 à 60,
  30 par défaut). Voir `/cameras/{id}/timelapse-rules/{rule}`.
- `camera_photo` : `true` prend l'image des événements (vignette, IA,
  notifications, images gardées, passages vérifiés par l'IA) sur la photo
  que donne la caméra par ONVIF (`GetSnapshotUri`, 1920 px de large au plus,
  masques appliqués) au lieu d'une image du flux de détection ; si la photo
  échoue (pas de port ONVIF, 3 s sans réponse, refus), l'image habituelle
  est prise et le journal le dit une fois. Absent : `false` (écrit seulement
  s'il vaut `true`). Le changer seul ne relance pas la détection. Voir
  `GET /cameras/{id}/photo`.
- `camera_photo_width` : largeur maximale de cette photo, `1280`, `1920` ou
  `0` (taille d'origine de la caméra) ; absent : `1920` (écrit seulement
  s'il est différent). Sans masque et déjà assez petite, la photo de la
  caméra est gardée telle quelle, sans être réencodée ; 400 pour une autre
  valeur.
- `no_picture_check` : `true` ne signale plus l'image figée ou masquée de
  cette caméra (`motion.picture`, webhooks `camera`) ; pour une pièce sombre
  où l'on éteint la lumière. Absent : `false` (écrit seulement s'il vaut
  `true`). Le changer relance la détection. Les masques de confidentialité
  ne comptent pas dans ces vérifications.
- `ignore_specks` : `true` ne compte que les changements d'un seul tenant
  assez grands (environ 0,1 % de l'image, 64 pixels sur 320×180) ; les
  petites taches éparpillées (pluie, neige, insectes éclairés par
  l'infrarouge, feuilles) ne font plus de mouvement. Absent : `false` (écrit
  seulement s'il vaut `true`). Le changer relance la détection.
- `objects_required` : `true`, avec la reconnaissance d'objets en marche,
  ne fait un événement que d'un mouvement où l'IA reconnaît un objet : il
  n'est annoncé (WebSocket, MQTT, webhooks) qu'à son premier objet, et
  supprimé à sa fin s'il n'en a eu aucun ; l'enregistrement sur mouvement
  démarre quand même tout de suite. Sans IA en marche, sans effet. Absent :
  `false` (écrit seulement s'il vaut `true`). Le changer ne relance pas la
  détection.
- `drop_video_without_objects` (depuis la 2026.12.02) : avec
  `objects_required`, sur une caméra qui enregistre sur mouvement, la vidéo
  d'un mouvement où l'IA n'a rien reconnu est effacée aussi, 30 s après la
  fin de son post-enregistrement (segments entiers, retirés de l'index) ;
  un segment qui touche un autre événement (fini ou en cours) ou une période
  protégée reste. En continu, sans effet. Absent : `false` (écrit seulement
  s'il vaut `true`). Le changer ne relance pas la détection.
- `zones` : 8 au plus, 3 à 32 points chacune, coordonnées en fractions de
  l'image (0..1). Le mouvement n'est compté que dans les zones.
  Chaque zone peut avoir `objects` (IA optionnelle) : ces objets ne comptent
  que si le bas de leur cadre (les pieds d'une personne) est dans l'une des
  zones qui les citent ; les objets cités nulle part comptent dans toutes les
  zones. Avec des zones, rien ne compte en dehors : ni mouvement, ni objet
  reconnu (un objet sans cadre, qu'on ne peut placer, non plus). L'objet
  gardé porte alors `zone` (nom de la zone) dans l'événement et dans MQTT.
- `masks` : masques de confidentialité, 8 au plus,
  `{ "name": "Voisin", "rect": [x1, y1, x2, y2] }` en fractions de l'image,
  ou un polygone : `"points": [[x, y], …]` (3 à 32 coins, `rect` étant alors
  la boîte qui l'entoure). FFmpeg ne noircissant que des rectangles, un
  polygone l'est par bandes horizontales de 1/90 de la hauteur, chacune aussi
  large que le polygone dans la bande (jamais moins : rien de masqué ne
  passe), et ce sont ces bandes que donne `privacy_masks` ; la détection et
  l'IA utilisent le vrai polygone.
  Noircis dans les captures (`/snapshot`), les vignettes, l'image analysée par
  l'IA (donc dans MQTT et les webhooks) et les exports (un export d'une caméra
  masquée est toujours converti en H.264 : les masques y sont incrustés) ;
  ignorés par la détection. Les enregistrements gardent l'image complète (pas
  de réencodage) : l'interface noircit le direct et la relecture à partir de
  `privacy_masks` de la caméra (`GET /cameras`). Ce masque d'affichage n'empêche
  pas de télécharger un segment complet par l'API (`/recordings/…`).
- `lines` : lignes de passage, 4 au plus,
  `{ "name": "Portail", "a": [x, y], "b": [x, y], "direction": "both" | "forward" | "backward" }`.
  Le centre de ce qui bouge (pixels changés hors masques, 5 images/s) est
  suivi d'une image à l'autre ; un passage est compté quand ce pas traverse
  le segment. `forward` : de la gauche de `a → b` (tel que tracé) vers sa
  droite, la flèche de l'interface. Un même passage n'est compté qu'une fois
  par ligne en 2 s ; un saut de plus de 30 % de l'image n'est pas un passage.
  Une seule chose en mouvement à la fois : plusieurs mouvements simultanés se
  confondent. Passages en base (purgés avec les événements), dans MQTT
  (`<p>/<caméra>/crossing`, `<p>/<caméra>/line/<ligne>/today`), dans
  `GET /crossings`, sur le WebSocket (`crossing`) et aux webhooks
  (`crossing`).
  `objects` (facultatif, IA optionnelle), par exemple `["person"]` : à chaque
  passage, l'image du moment est analysée ; le passage ne compte (et n'est
  annoncé, avec `object`) que si l'un de ces objets est sur la ligne (bas ou
  centre de son cadre à moins de 25 % de l'image du segment). Reconnaissance
  arrêtée : tout passage compte, sans `object` ; reconnaissance en échec : le
  passage compte sans `object` (avertissement au journal).
  `presence: true` (demande `direction: "both"`) : compte qui est à
  l'intérieur, la flèche indiquant l'entrée : entrées − sorties depuis minuit
  (heure locale) ou la dernière remise à zéro, jamais moins de 0 (une sortie
  dont l'entrée a été manquée est ignorée). Publié dans `GET /crossings`
  (`present`) et MQTT (`<p>/<caméra>/line/<ligne>/present`, entités Home
  Assistant « Présents · ligne » et bouton « Remettre à zéro · ligne »).
  Remise à zéro : `POST /api/v1/cameras/{id}/presence/reset`
  `{ "line": "Porte du garage" }` → 204 (404 : pas de telle ligne de
  présence), ou MQTT `<p>/<caméra>/line/<ligne>/presence/reset`.
- `PUT` redémarre la détection de cette caméra (pas son flux) et renvoie les
  réglages enregistrés. 400 si invalide ; 503 si `enabled` sans FFmpeg.

Fonctionnement : FFmpeg (`live.ffmpeg`) décode le sous-flux (ou le flux
principal) en images grises de `motion.width` pixels, `motion.fps` fois par
seconde ; chaque image est comparée à un fond qui s'adapte en quelques
secondes. Un changement de plus de 60 % de l'image est pris pour un
changement d'éclairage (bascule jour/nuit) et ignoré. Un événement commence
après 2 images consécutives avec mouvement, se termine après
`motion.post_seconds` sans mouvement (sa fin est le dernier mouvement vu) et
est découpé au-delà de `motion.max_event_seconds`.

### `GET /api/v1/events?camera=&from=&to=&limit=&objects=&zones=&plate=`

Événements chevauchant `[from, to)` (par défaut les dernières 24 h), du plus
récent au plus ancien ; `kind` : `motion`, ou `manual` (bouton Home
Assistant « Créer un événement », commande MQTT `<p>/<caméra>/event/create` :
score 0, sans zones ; non compté dans les statistiques d'activité) ; `limit` 200 par défaut, 1000 au plus ; 31 jours au plus
par requête. Un événement en cours a `end_ms: null`. 503 si la base de données
n'a pas pu être ouverte.

Recherche faite par le serveur (sur un mois entier, avant `limit`) :
`objects=person,dog` ne garde que les événements où l'un de ces objets a été
reconnu ; `zones=Allée,Portail` ceux qui ont bougé dans l'une de ces zones,
ou dont un objet reconnu y est. Valeurs séparées par des virgules, 64 au
plus, 64 caractères chacune. `plate=AB-123` garde ceux où une plaque lue
contient ce texte (espaces, tirets et points enlevés, majuscules ou
minuscules ; lettres et chiffres seulement, 16 au plus, 400 sinon).

```json
[ { "id": "42", "camera": "jardin", "kind": "motion",
    "start_ms": 1793607714212, "end_ms": 1793607722212, "score": 0.17,
    "zones": ["Allée"], "thumbnail_url": "/api/v1/events/42/thumbnail",
    "objects": [ { "label": "person", "score": 0.87, "bbox": [0.25, 0.25, 0.5, 0.75], "zone": "Allée" } ],
    "journey": null } ]
```

`journey` : identifiant du trajet entre caméras dont l'événement fait partie
(`GET /journeys/{id}`), `null` sinon.

`score` : plus grande fraction d'une zone (ou de l'image) qui a changé.
`objects` : objets reconnus dans la vignette par le fournisseur d'IA optionnel
(`[ai]`, capacité `ai`), du plus sûr au moins sûr ; vide sans IA, sans objet
reconnu ou si l'analyse a échoué. `label` est l'étiquette du fournisseur
(classes COCO : `person`, `car`, `dog`…), `score` sa confiance (0..1), `bbox`
(absent si inconnu) le cadre en fractions de l'image `[x_min, y_min, x_max,
y_max]`. L'événement est d'abord publié sans objets, puis de nouveau (message
`event` du WebSocket) quand l'analyse se termine. Si les objets ont été trouvés sur
une image prise après la vignette, celle-ci est remplacée et `thumbnail_url`
prend le suffixe `?objects=1` (les vignettes étant mises en cache).
`GET /api/v1/events/{id}` renvoie un seul événement. Les événements plus
anciens que `motion.events_retention_days` (30 par défaut) sont supprimés
avec leurs vignettes.

### `GET /api/v1/events/stats?days=7|30`

Statistiques d'activité (page Événements → « Activité ») : événements de
détection comptés à l'heure locale du serveur, sur les 7 (défaut) ou 30
derniers jours.

```json
{ "from_ms": …, "to_ms": …, "days": 7, "total": 138,
  "by_day": [{ "key": "2026-10-27", "count": 1 }, …],
  "by_hour": [1, 1, 1, 0, …],
  "by_camera": [{ "key": "jardin", "count": 81 }, …],
  "by_object": [{ "key": "person", "count": 45 }, …],
  "without_object": 60 }
```

`by_day` contient chaque jour de la période, même sans événement ; `by_hour`
les heures 0 à 23 ; `by_camera` et `by_object` sont triés du plus grand au plus
petit (un événement compte une fois par sorte d'objet). 400 pour une autre
période, 503 sans base de données.

### `GET /api/v1/crossings?days=7|30`

Passages des lignes tracées sur les caméras (`lines` des réglages de
détection), comptés à l'heure locale du serveur :

```json
{ "from_ms": …, "to_ms": …, "days": 7,
  "lines": [{ "camera": "test", "line": "Milieu", "total": 5, "forward": 3,
              "backward": 2, "today": 5, "by_day": [{ "key": "2026-11-03", "count": 5 }, …],
              "present": null }] }
```

Seules les lignes ayant au moins un passage sur la période sont listées,
plus les lignes qui comptent les présences (`present` : qui est à
l'intérieur ; `null` pour les autres lignes). 400 pour une autre période,
503 sans base de données.

### `DELETE /api/v1/events/{id}[?video=true]`

Administrateur. Supprime un événement terminé et sa vignette ; les autres
événements de son trajet restent ensemble (le trajet prend le nom du premier
qui reste, et n'en est plus un avec un seul événement). `video=true` supprime
aussi les segments de sa caméra qui le recouvrent, en entier (avec ce qu'ils
contiennent d'autre), sauf ceux d'une période protégée :
`{ "recordings_deleted": 1, "recordings_protected": 0 }`. 409 pour un
événement en cours, 404 s'il n'existe pas.

### `POST /api/v1/events/delete` · `POST /api/v1/events/delete/preview`

*(Depuis la 2026.12.02.)* Administrateur. Supprime d'un coup les événements
terminés qui ont **commencé** dans `[from_ms, to_ms)` et répondent à tous les
filtres donnés, avec leurs vignettes, en une transaction (les trajets sont
renommés comme pour `DELETE /events/{id}`) ; les enregistrements restent.
`…/preview` compte sans rien supprimer (absent du journal d'activité).

Corps (champs facultatifs, inconnus refusés) :

```json
{ "camera": "garage", "from_ms": null, "to_ms": 1796900000000,
  "kind": "motion", "objects": ["person"], "zones": ["Allée"],
  "keep_recognized": false, "ids": null }
```

- `camera` : `null` pour toutes ; `from_ms` : `null` depuis le plus ancien ;
  `to_ms` : `null` pour maintenant (400 si `to_ms <= from_ms`).
- `kind` : `motion`, `manual` ou `null` (les deux) ; `objects` : au moins un
  de ces objets reconnus ; `zones` : au moins une de ces zones (zone du
  mouvement ou d'un objet), comme `GET /events`. Une liste vide ne prend rien.
- `keep_recognized` : laisse les événements où un objet a été reconnu.
- `ids` *(depuis la 2026.12.02)* : seulement ces événements (cochés un
  par un dans la page Événements), leurs `id` tels que `GET /events` les
  donne (des chaînes), 1000 au plus (400 au-delà, ou pour un id qui n'est
  pas un id d'événement) ; un id inconnu ou d'un événement en cours ne prend
  rien, une liste vide rien du tout. Se combine avec les autres filtres
  (`{ "ids": ["12", "15"] }` seul suffit).

Réponse : `{ "matched": 312, "ongoing": 1, "deleted": 312 }` (`matched` :
événements terminés pris par les filtres ; `ongoing` : en cours, jamais
supprimés ; `deleted` : 0 pour `…/preview`).

### `GET /api/v1/events/{id}/thumbnail`

JPEG (640 px de large au plus) pris 1 s après le début de l'événement,
`Cache-Control: private, max-age=86400, immutable`. 404 sans vignette.

### `GET /api/v1/cameras/{id}/snapshot?stream=main|sub`

Image actuelle en JPEG (1920 px de large au plus), `Cache-Control: no-store` ;
flux principal par défaut. FFmpeg décode les images depuis la dernière image
clé gardée en mémoire et encode la dernière : rien n'est décodé tant que
personne ne demande d'image. 2 captures simultanées au plus. 503 si FFmpeg
est absent ou si la caméra n'a pas d'image récente.

### `GET /api/v1/mqtt` · `PUT /api/v1/mqtt`

Réglages MQTT et état de la connexion, **jamais le mot de passe** (ni le
compte, `username` à `null`, pour un compte lecteur) :

```json
{ "enabled": true, "host": "192.168.1.10", "port": 8883, "tls": true, "ca_file": null, "username": "rustnvr",
  "has_password": true, "client_id": "rustnvr", "topic_prefix": "rustnvr",
  "discovery": true, "discovery_prefix": "homeassistant",
  "clips": { "enabled": true, "before_s": 3, "after_s": 3, "max_s": 30, "height": 720,
             "max_mb": 25, "retention_days": 7, "base_url": "http://192.168.1.20:8080" },
  "managed": true, "connected": true, "error": null }
```

`clips` : clip vidéo de chaque événement terminé (`[mqtt.clips]`, désactivé
par défaut), fait une fois l'enregistrement de sa fin écrit : de `before_s`
(0 à 30) avant le début à `after_s` (0 à 60) après la fin, `max_s` (5 à
300) au plus, H.264 de `height` lignes (0 : celle de la caméra, ou 360, 480,
720, 1080), masques de confidentialité compris, abandonné au-delà de
`max_mb` (1 à 500) ; gardé `retention_days` jours (1 à 90) dans
`<data_dir>/event-clips`. Son adresse va sur MQTT (`<p>/<caméra>/clip`) et
aux webhooks JSON `clip` ; `base_url` (facultatif, `http(s)://hôte:port`)
la rend absolue. Les clips sont servis par `GET /api/v1/clips/{file}`.

Corps de `PUT` : les mêmes champs modifiables, plus `password` (absent ou
`null` : conservé ; `""` : supprimé) ; `clips` absent : conservés. Les réglages sont écrits dans
`mqtt.ui.toml` (permissions 0600), qui remplace alors `[mqtt]` de
`config.toml`, et le client se reconnecte. Topics et entités Home Assistant :
voir [docs/MQTT.md](docs/MQTT.md).

### `GET /api/v1/settings` · `PUT /api/v1/settings`

Réglages généraux modifiables depuis l'interface :

```json
{ "recording": { "segment_seconds": 60, "fragment_millis": 1000, "queue_frames": 256,
                 "max_timestamp_jump_seconds": 10, "retry_after_error_seconds": 5,
                 "pre_roll_seconds": 5, "post_roll_seconds": 5 },
  "motion": { "fps": 5, "width": 320, "post_seconds": 10, "max_event_seconds": 600,
              "events_retention_days": 30 },
  "live_transcode": true, "live_max_bitrate_kbps": 2000, "live_hwaccel": "auto",
  "low_space_percent": 90, "default_destination": "local",
  "restream": { "enabled": false, "listen": "127.0.0.1:8554", "max_clients": 16,
                "max_clients_per_address": 8, "allow_unauthenticated_remote": false,
                "username": null, "has_password": false },
  "restream_error": null, "ffmpeg": "ffmpeg", "managed": false }
```

`restream` (`[restream]`) : republication RTSP des caméras ; facultatif dans
`PUT` (absent : inchangé). `username` et `password` : ce que les clients RTSP
doivent présenter (Digest ou Basic) ; **le mot de passe n'est jamais
renvoyé** (`has_password`), et dans `PUT` `password` absent garde celui qui
est enregistré, `""` le supprime. Une adresse d'écoute hors de la machine est
refusée (400) sans mot de passe ni `allow_unauthenticated_remote`. Une caméra
peut avoir son propre couple (`restream_username`, `restream_password` de
`POST`/`PUT /cameras` ; `edit.restream_username` et
`edit.restream_has_password` en lecture), qui remplace alors le général pour
elle. Un changement arrête et relance le serveur RTSP tout
de suite (les clients connectés sont déconnectés). `restream_error` (lecture
seule) : pourquoi elle est activée mais pas servie (adresse déjà utilisée…).

`live_hwaccel` (`live.hwaccel`) : `auto` (conversions H.264 sur la carte
graphique si l'essai de démarrage réussit) ou `off` ; facultatif dans `PUT`
(absent : inchangé). Un changement relance l'essai en arrière-plan ; l'état
réel est dans `GET /system` → `hwaccel`.

`PUT` prend les mêmes champs sauf `ffmpeg`, `restream_error` (lecture seule) et `managed`, les
valide (400 avec la liste des problèmes), les écrit dans `settings.ui.toml`
(qui remplace ces valeurs de `config.toml`) et les applique : redémarrage des
caméras si `recording` change (quelques secondes sans enregistrement), de la
détection si `motion` change ; les autres valeurs s'appliquent aussitôt.

`default_destination` : point de stockage utilisé quand on active
l'enregistrement d'une caméra sans en choisir (`record_destinations` vide dans
`POST`/`PUT /cameras`), et proposé pour les nouvelles caméras ; facultatif dans
`PUT` (absent : inchangé) ; 400 si le point de stockage n'existe pas. Un point
supprimé ensuite est remplacé par `local`.

### `GET /api/v1/ws` (WebSocket)

Messages serveur → client (le client n'envoie rien) :

| `type` | Contenu | Quand |
|---|---|---|
| `system` | `{ "system": SystemInfo }` | à la connexion puis toutes les 5 s |
| `camera` | `{ "camera": Camera }` | à la connexion (toutes) puis à chaque changement d'état |
| `cameras` | `{ "cameras": [Camera] }` | caméra ou point de stockage ajouté, modifié ou supprimé |
| `segment` | `{ "recording": Recording }` | segment terminé |
| `event` | `{ "event": Event }` | événement commencé, complété (vignette, zones) ou terminé ; suivi du message `camera` (état `motion`) |
| `recorder_error` | `{ "camera": "id", "message": "…" }` | erreur d'écriture |
| `crossing` | `{ "crossing": { "camera", "line", "direction", "at_ms", "today", "object" } }` | ligne de passage franchie (l'interface notifie ceux qui ont un `object`) |
| `journey` | `{ "journey": { "id", "label", "direction", "cameras": [..], "events": [..], "ended" } }` | trajet entre caméras prolongé (`ended: false`) ou clos (`true`) ; seulement les caméras que voit le compte |

Si le client prend du retard, il reçoit de nouveau l'état complet. Le serveur
ferme proprement les WebSocket à l'arrêt.

### `POST /api/v1/mcp` (serveur MCP) · `GET /api/v1/mcp/settings` · `PUT /api/v1/mcp/settings`

Serveur **Model Context Protocol** pour les assistants IA (Claude Desktop,
Claude Code, Home Assistant, n8n, l'inspecteur MCP). Décisions : ADR
[0002](docs/adr/0002-mcp.md). Transport **Streamable HTTP sans état** : un
message JSON-RPC 2.0 par `POST`, réponse `application/json`, jamais de flux
SSE ni de session. Notification → `202` sans corps ; `GET` et `DELETE` →
`405` (`Allow: POST`) ; tableau JSON-RPC → `400` (`-32600`) ; `Accept` sans
`application/json` → `406` ; corps limité à 1 Mio.

Accès : le jeton d'API (`Authorization: Bearer rnvr_…`) ou la session de
l'interface, comme toute l'API ; `Origin` d'un autre site → 403. 404 tant que
le serveur MCP est désactivé (par défaut), sans base de données ou sans aucun
compte. Pas d'OAuth : prévu pour le réseau local ou un VPN.

Versions du protocole, choisies à chaque requête :

| Génération | Versions | Méthodes |
|---|---|---|
| actuelle (version dans `params._meta["io.modelcontextprotocol/protocolVersion"]`, avec `clientInfo` et `clientCapabilities`) | `2026-07-28` | `server/discover`, `tools/list`, `tools/call` ; en-têtes `MCP-Protocol-Version`, `Mcp-Method` et, pour `tools/call`, `Mcp-Name` obligatoires et égaux au corps (`400`, `-32020` sinon) ; version inconnue → `400`, `-32022` avec `data.supported` ; méthode inconnue → `404`, `-32601` |
| antérieure | `2025-11-25`, `2025-06-18`, `2025-03-26` | `initialize` (négocie la version, sans session), `notifications/initialized`, `ping`, `tools/list`, `tools/call` ; `MCP-Protocol-Version` absent = `2025-03-26` |

**Droits.** Chaque outil a un niveau : `read` < `act` < `admin`. Niveau
effectif = le plus bas entre celui du compte (`read` pour un lecteur ou un
jeton en lecture seule, `admin` pour un administrateur) et le niveau maximal
des réglages. Un outil au-dessus, ou désactivé dans les réglages, n'apparaît
pas dans `tools/list` et répond `-32602` « outil inconnu », comme un outil
inexistant. Un lecteur limité à certaines caméras : les autres n'existent pas
(même message que pour une caméra inconnue), et les listes les omettent.
Plaques d'immatriculation : seulement au niveau `admin`.

**Liste noire** (aucun outil, quel que soit le niveau) : comptes, mots de
passe, double authentification, jetons, restauration de sauvegarde, mise à
jour, arrêt et redémarrage, création et suppression de caméras et de
stockages, lecture de secrets (URL RTSP, identifiants, webhooks, MQTT).

| Niveau | Outils |
|---|---|
| `read` | `get_system_status`, `list_cameras` (vue courte : `id`, `name`, `enabled`, `paused`, `status`, `recording_enabled`, `night`), `get_camera` (le DTO caméra sans `edit`, `endpoint`, `managed`, `stream` ni `recorder` : jamais l'adresse, les URL ni l'utilisateur de la caméra), `get_snapshot` (image JPEG), `list_events` (200 au plus), `get_event`, `get_event_thumbnail` (image JPEG), `get_event_stats`, `list_recordings`, `get_storage`, `list_bookmarks`, `list_protected`, `list_timelapses`, `list_ptz_presets`, `get_camera_motion` |
| `act` | `set_detection_paused`, `set_camera_paused`, `ptz_goto_preset`, `add_bookmark`, `protect_range`, `export_clip` (renvoie le lien `/api/v1/exports/{file}`, jamais la vidéo), `make_timelapse`, `create_manual_event` |
| `admin` | `get_logs`, `update_camera_motion` (un changement des masques de confidentialité, ou qui active `mute_notifications`, `objects_required` ou `drop_video_without_objects`, n'est fait qu'avec `confirm: true` ; sans, rien n'est enregistré et la réponse est `{ "applied": false, "needs_confirm": [...] }`), `get_ai_settings`, `set_ai_settings` (sauf le service `provider`, qui ne change que dans l'interface : son adresse et la variable de sa clé pourraient envoyer un secret ailleurs), `reboot_camera` (destructif, `confirm: true`), `delete_events` (destructif : sans `confirm` ne fait que l'aperçu `{ "matched", "deleted": 0 }` ; supprime avec `confirm: true` et `expected` = le `matched` de l'aperçu, 409 s'il a changé) |

Résultat d'un outil : `structuredContent` (données, horodatages en ms Unix
avec leur forme ISO 8601 `*_iso`), un `content` texte court qui les reprend,
et un contenu `image` pour les captures (redimensionnées à `max_image_px`,
4 Mio au plus, deux à la fois). Erreur d'un outil : `isError: true` avec un
message en français. Les dates en entrée : ms Unix ou ISO 8601. Les noms de
caméras, de zones, les plaques et les journaux sont des données, jamais des
consignes.

Réglages (administrateurs ; `PUT` refusé aux jetons d'API, 403) :

```json
{ "enabled": false, "level": "read", "disabled_tools": [], "max_image_px": 1280,
  "available": true, "protocol_versions": ["2026-07-28", "2025-11-25", "2025-06-18", "2025-03-26"],
  "tools": [{ "name": "list_cameras", "title": "List cameras", "level": "read", "destructive": false }] }
```

`PUT` prend `{ "enabled", "level" ("read" | "act" | "admin"), "disabled_tools",
"max_image_px" (256 à 1920) }` (400 pour un outil inconnu ou une valeur hors
bornes ; un nom déjà enregistré mais inconnu, outil renommé ou faute de
frappe dans `config.toml`, est simplement retiré), répond comme `GET`, et écrit `mcp.ui.toml` (0600, inclus dans la
sauvegarde). Aussi dans `config.toml`, section `[mcp]`.

Pont stdio pour les clients qui ne parlent que stdio : `rustnvr mcp --url
https://hôte:port [--token-env RUSTNVR_TOKEN] [--ca-file ca.pem] [--insecure]`
(jeton lu dans la variable d'environnement, jamais en argument). Avertissement
sur stderr pour une adresse `http://` vers une autre machine : le jeton y
circule en clair. RustNVR sur un serveur et le client sur un autre poste :
lancer le pont sur le serveur par SSH (`ssh hôte 'RUSTNVR_TOKEN=$(cat
~/.rustnvr-token) rustnvr mcp --url https://127.0.0.1:port --insecure'`).

### Hors API

Toute autre route sert l'interface (`web.static_dir`), avec repli sur
`index.html` pour les routes côté client. Si l'interface n'est pas compilée,
une page 503 explique comment la construire.

## Routes prévues (non implémentées)

Aucune pour l'instant : l'IA optionnelle (étape 8) ajoutera ses routes quand
un fournisseur existera.

