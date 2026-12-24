# Journal des versions

Résumé de chaque version ; les notes complètes (captures, commandes,
précautions) sont sur la page de chaque
[release](https://github.com/Guiyomee/RustNVR/releases). Versions
« calendrier » : année.mois.numéro dans le mois.

## Non publiée

### Nouveautés
- **Direct WebRTC** : diffusion H.265 sans réencodage pour les récepteurs
  compatibles, avec conversion H.264 pour les autres.

### Corrections
- **WebRTC** : une offre de repli sans vidéo H.264 compatible ne coupe
  plus la session H.265 en cours.
- **WebRTC** : le repli H.264 conserve la place du spectateur même à la
  limite de huit connexions. La vidéo H.265 reste disponible lorsque le
  client partage le transport de la piste audio (`max-bundle`).
- **Direct WebRTC** : vérification du niveau H.265 négocié, y compris lors
  d’un changement de flux. Le délai de décodage commence à la réception de
  la vidéo, après la connexion et l’attente de la première image clé.
- **Direct** : la limite de huit spectateurs par caméra est commune aux
  flux directs et convertis, en WebSocket comme en WebRTC.
- **Direct WebRTC** : le lecteur conserve l’image quand le son arrive
  dans un flux distinct, au lieu de remplacer la vidéo par le son.

## 2026.12.02 (2026-12-15)

### Nouveautés
- **Serveur MCP pour les assistants IA** (Paramètres → Intelligence
  artificielle → onglet « MCP », désactivé par défaut) : Claude Desktop,
  Claude Code, Home Assistant, n8n… consultent et pilotent RustNVR avec les
  droits du jeton d'API utilisé — caméras, événements, captures et vignettes,
  enregistrements, stockage, signets ; selon le niveau choisi (lecture,
  action, administration), pause de la détection, positions PTZ, export
  d'extrait (un lien, jamais la vidéo), événement manuel, suppression
  d'événements en deux temps. Comptes, jetons, sauvegardes, mises à jour et
  caméras ne sont jamais accessibles. Les actions sont notées au journal
  d'activité (`mcp:<outil>`). Adresse `POST /api/v1/mcp` (Streamable HTTP,
  versions 2026-07-28 et antérieures), et `rustnvr mcp --url …` pour les
  clients en stdio (par SSH quand RustNVR tourne sur un serveur ; il
  avertit si le jeton passerait en clair). Les caméras sont données sans
  adresse, URL ni utilisateur ; toucher aux masques de confidentialité ou
  couper les notifications demande une confirmation. Prévu pour le réseau
  local ou un VPN (pas d'OAuth).
  Voir docs/AI.md. Proposé et écrit par gogui63 (PR GitHub #41).
- **Événement manuel par l'API** : `POST /api/v1/cameras/{id}/events`,
  comme la commande MQTT `event/create`.
- **Interface en danois**, traduite par Bent (SirBlondieDK, issue #38) :
  Paramètres → Général → Langue → « Dansk ».
- **Capteurs « Véhicule » et « Animal » dans Home Assistant** (avec l'IA),
  comme le capteur « Personne » : `ON` quand une voiture, un camion, un bus,
  une moto, un vélo… (ou un chien, un chat, un oiseau…) est reconnu pendant
  le mouvement, `OFF` à sa fin. Sujets MQTT `rustnvr/<caméra>/vehicle` et
  `…/animal`, annoncés par la découverte automatique. Demande de gogui63
  (issue #27).
- **Clips vidéo des événements pour Home Assistant et les webhooks**
  (Paramètres → MQTT → « Clips des événements », désactivé par défaut) : à la
  fin de chaque événement, une fois son enregistrement écrit, RustNVR en fait
  un MP4 (secondes avant et après, durée, taille et définition au choix,
  masques de confidentialité compris, gardé 7 jours par défaut). Son adresse
  arrive dans Home Assistant (capteurs « Clip en cours » et « Dernier clip »,
  dont l'état est l'heure de l'événement et l'attribut `clip_url` l'adresse ;
  sujet MQTT `rustnvr/<caméra>/clip`) et aux webhooks JSON qui cochent
  « Clip prêt » (`clip_url`) : de quoi recevoir la vidéo sur son téléphone.
  L'adresse s'ouvre sans compte mais est impossible à deviner. Demande de
  gogui63 (issue #28).
- **Time-lapses au choix** (onglet Détection, « Ajouter un time-lapse »,
  4 par caméra) en plus du time-lapse quotidien : une image toutes les X
  secondes, minutes ou heures entre deux heures (même à cheval sur minuit,
  21:00 → 07:00), une image par jour à la même heure (saisons, chantier),
  seulement les moments avec un événement, ou la journée complète de minuit
  à minuit ; une vidéo par jour, semaine, mois, trimestre, semestre ou
  année, avec la définition, la vitesse et la durée de conservation au
  choix, et une estimation de la place prise. Pour une caméra qui
  n'enregistre que sur mouvement, l'éditeur prévient que la vidéo sautera
  les heures sans enregistrement, et la liste des vidéos donne la part des
  heures enregistrées. Tout se fait la nuit à
  partir des enregistrements, à basse priorité. Les vidéos se regardent dans
  l'onglet Enregistrements ; chaque vidéo prête est annoncée sur MQTT
  (`rustnvr/<caméra>/timelapse`) et aux webhooks JSON (« Time-lapse prêt »),
  avec un lien sans compte quand les clips des événements sont activés.
  « Préparer… » (onglet Enregistrements) fait aussi un time-lapse tout de
  suite pour un jour choisi : le quotidien, un de ceux enregistrés, ou un
  « Sur mesure » réglé sur le moment (rangé dans « À la demande », gardé
  30 jours), avec son avancement en pourcentage. Images et vidéos sont
  rangées avec les enregistrements de la caméra (sur le NAS s'ils y sont) ;
  une vidéo refaite remplace l'ancienne, même sur un autre stockage.
  Demande de gogui63 (issue #24).
- **Événement manuel avec un début et une fin** : `ON` envoyé sur
  `rustnvr/<caméra>/event/create` ouvre un événement (et l'enregistrement
  d'une caméra « sur mouvement ») jusqu'au `OFF`, une heure au plus. Pour une
  caméra qui détecte elle-même les personnes et prévient Home Assistant :
  une automatisation suffit à faire enregistrer RustNVR le temps de la
  détection. `PRESS` et un nombre de secondes marchent comme avant. Demande
  du forum HACF.
- **Entité « Dernier time-lapse » dans Home Assistant** : la dernière vidéo
  de time-lapse prête de la caméra, avec ses adresses en attributs. Le
  time-lapse quotidien est maintenant annoncé lui aussi, sur MQTT
  (`rustnvr/<caméra>/timelapse`, règle « Quotidien ») et aux webhooks
  « Time-lapse prêt ».
- **Supprimer plusieurs événements d'un coup** : page Événements,
  « Supprimer des événements… » ouvre une fenêtre avec ses propres filtres
  (caméra, période — dont « plus vieux que 7 / 30 jours » —, type, zone,
  objets reconnus), pré-remplis avec ceux de la page, et le nombre
  d'événements qui partiront, recalculé à chaque changement. Avec l'IA, le
  type « Mouvement sans détection IA », choisi d'office, vide le bruit
  (ombres, pluie) sans perdre les passages de personnes. Tout part en une fois, sans
  limite de nombre, après un second clic ; ceux en cours et les vidéos
  restent. Demande d'Anthony86 sur HACF.
- **Ne garder que les vidéos où l'IA a reconnu quelque chose** (au choix,
  par caméra) : onglet Détection, sous « Seulement si l'IA reconnaît un
  objet », la case « Effacer aussi la vidéo de ces mouvements » efface, pour
  une caméra qui enregistre sur mouvement, la vidéo des mouvements où l'IA
  n'a vu ni personne, ni véhicule, ni animal. Une vidéo partagée avec un
  autre événement ou dans une période protégée reste. Demande du forum
  HACF.
- **Supprimer plusieurs images d'un coup** : page Images, « Supprimer des
  images… » ouvre la même fenêtre (caméra, période, type, objets) avec le
  nombre d'images et la place qu'elles prennent. Le type « Sans détection
  IA », choisi d'office, efface les images où l'IA n'a rien retenu ; les
  événements et les vidéos restent.
- **Interface traduisible dans d'autres langues** : le code ne contient plus
  de mots, chaque texte a une clé et les langues sont des fichiers
  `web/src/locales/<code>.json` : `en.json` sert de référence et de secours,
  seul compilé dans l'interface ; `fr.json`, complet, et les autres sont
  installés comme de simples fichiers dans le dossier `lang` de l'interface,
  et chacun donne le nom de sa langue. Sans choix, le navigateur prend sa
  propre langue si elle existe, l'anglais sinon. Une langue peut aussi venir de
  `<dossier de config.toml>/lang/<code>.json`, lu par RustNVR : pour
  essayer une traduction sans attendre une version, ou changer quelques
  mots du français ou de l'anglais. Paramètres → Général → Langue liste les
  langues avec leur part traduite ; un texte non traduit reste en anglais.
  Un traducteur n'a qu'à remplir un fichier, depuis son navigateur sur
  GitHub (guide dans `web/src/locales/README.md`). Les messages du serveur
  et les noms des entités Home Assistant restent en français. Proposition
  de SirBlondieDK, qui offre une traduction en danois (issue #38).

### Améliorations
- **Page Caméras : le nom de chaque caméra se voit comme un lien** (en
  couleur, avec « › ») vers sa page (réglages, détection, time-lapses,
  enregistrements) ; sur téléphone, toute la carte de la caméra l'ouvre
  (gogui63 sur Discord). Le mot « aucun » (pas de sous-flux) y est aussi
  traduit maintenant.
- **Cocher des événements pour les supprimer ensemble** : page Événements,
  « Sélectionner » (administrateur) met une case sur chaque événement ; un
  clic coche au lieu d'ouvrir, un trajet se coche en entier, « Tout
  sélectionner » prend ceux affichés. « Supprimer la sélection » les
  supprime en une fois après confirmation (1000 au plus) ; ceux en cours ne
  se cochent pas, les vidéos restent. Demandé par le mainteneur.
- **L'IA voit les petits animaux de loin** : quand ce qui bouge est petit
  (un chat au fond du jardin, une dizaine de pixels une fois l'image
  réduite pour le modèle) et qu'aucun objet reconnu sur l'image entière ne
  le recouvre, elle regarde à nouveau un carré autour de ce mouvement, pris
  dans le flux principal en pleine définition. Les cadres trouvés sont
  replacés sur l'image entière ; une voiture garée ailleurs dans l'image
  n'empêche plus ce second regard. La zone du mouvement ne tient compte que
  des groupes de pixels changés : les points isolés (bruit de l'image,
  feuilles) et l'horloge de la caméra sont laissés de côté. Activé par défaut (Paramètres → Intelligence
  artificielle, « Regarder de plus près ce qui bouge peu », `ai.zoom`) ;
  une analyse de plus seulement dans ce cas. Signalé par gogui63 pendant la
  bêta.
- **Page Événements : le nom de l'objet reconnu en titre** : un événement
  où l'IA a reconnu quelque chose s'appelle « Voiture », « Personne »…
  au lieu de « Mouvement » (le score reste dessous). Et la page garde la
  caméra, la période et les types cochés d'une visite à l'autre, dans ce
  navigateur. Suggéré par gogui63 pendant la bêta.
- **Direct sur iPhone** (iOS 17.1 et plus) : le direct utilise « Managed
  Media Source », la variante d'Apple de Media Source Extensions, quand le
  navigateur n'a pas la version classique, au lieu d'afficher « Direct
  impossible ». Rien ne change côté serveur. Pas encore essayé sur un
  iPhone, ni dans l'app Home Assistant. Signalé par Zeroth25 (issue #39).
- **Clips des événements plus vite prêts** : quand la caméra n'enregistre
  plus (caméra « sur mouvement » à la fin de l'événement, caméra en pause),
  le clip est fait aussitôt au lieu d'attendre jusqu'à une minute.
- **Un dossier de stockage refusé dit pourquoi** : en ajoutant un point de
  stockage, le message dit si le dossier n'existe pas, si le compte de
  RustNVR (son uid) n'a pas le droit d'y écrire (droits du dossier ou
  options du partage réseau), si le disque est en lecture seule ou plein.
- **IA plus lente sans ONNX Runtime signalée** : quand l'IA intégrée tourne
  sur tract (ONNX Runtime introuvable, par exemple après une compilation
  à la main),
  Paramètres → IA le dit et indique comment l'installer.
- **Liste des enregistrements d'une caméra plus courte** : l'onglet
  Enregistrements montre les 10 plus récents du jour, « Afficher les N
  autres » déplie le reste ; les time-lapses, juste en dessous, restent en
  vue.
- **Masques de confidentialité en polygone** : onglet Détection, bouton
  « Polygone », cliquer les coins puis « Terminer » ; chaque coin se fait
  ensuite glisser pour ajuster le masque (les coins des rectangles aussi,
  pour les redimensionner). Le masque suit une
  fenêtre en biais, un toit ou un bout de rue au lieu d'un grand rectangle.
  Il est noirci partout comme les rectangles (direct, relecture, vignettes,
  captures, clips, exports, time-lapse) par fines bandes qui le recouvrent
  toujours entièrement ; la détection et l'IA suivent le vrai polygone. Les
  masques rectangulaires existants ne changent pas.
- **Une webcam USB qui ne démarre pas dit toujours pourquoi** : le message
  « FFmpeg s'est arrêté » perdait parfois la raison donnée par FFmpeg
  (périphérique absent, format refusé) quand celui-ci s'arrêtait aussitôt.

### Corrections
- **Caméra H.265 coupée par un paquet mal formé** : une source qui envoyait
  de temps en temps un paquet à l'en-tête invalide (erreur
  `zero temporal_id_plus1 in NAL header`) voyait sa connexion fermée, puis
  attendait de plus en plus longtemps avant de revenir. Ce paquet est
  maintenant ignoré comme un paquet perdu : l'image en cours est écartée,
  l'enregistrement reprend à l'image clé suivante, la connexion reste
  ouverte. Signalé par Zeroth25 (issue #39).
- **Cases « Personne », « Véhicule », « Animal » grisées après avoir activé
  l'IA** : la page Événements ne les rendait cochables qu'après un
  rafraîchissement ; elles le deviennent dès l'enregistrement des réglages
  de l'IA. Signalé par gogui63 pendant la bêta.
- **Faux mouvements toutes les heures, au démarrage et à l'arrêt** (depuis
  la 2026.12.01, caméras H.265) : chaque fois que RustNVR lançait le
  programme de détection d'une caméra (toutes les heures, au démarrage, à
  la reprise après une pause), la première image clé était perdue et les
  images suivantes, jusqu'à la prochaine image clé, sortaient abîmées. De
  jour, cela faisait un mouvement, donc un événement, un clip et une
  notification. Corrigé : la première image est gardée. À l'arrêt, la
  détection n'est plus relancée inutilement.
- **Direct converti en H.264 sur la carte graphique** : pour les caméras
  H.265, la conversion sur la puce graphique échouait pour la même raison
  et repassait sur le processeur ; le direct converti pouvait commencer
  par quelques secondes d'image abîmée (H.265) ou attendre l'image clé
  suivante (H.264). La puce graphique décode à nouveau ces caméras.
- **Google Coral refusé (« accès refusé ») dans une installation Debian ou
  Proxmox sans carte graphique** : le service systemd cachait les
  périphériques du Coral (`PrivateDevices=yes`). L'installation et les
  mises à jour donnent maintenant l'accès au service quand un Coral est
  branché (USB ou PCIe), ou quand le conteneur a reçu le bus USB par
  `rustnvr-lxc.sh --coral`. Sur une installation existante, la mise à jour
  vers cette version est encore faite par l'ancien script et ne le pose
  pas : un second `rustnvr-update` juste après l'applique. Signalé par
  nZAngel sur le forum HACF.
- **Une mise à jour applique tout de suite les corrections de
  l'installation** : `rustnvr-update` passe la main au `install.sh` de
  l'archive téléchargée quand il est différent du sien. Avant, c'était le
  script de la version précédente qui installait, et une correction de
  l'installation (droits du service, périphériques…) n'arrivait qu'à la
  mise à jour suivante. Vaut pour les mises à jour lancées depuis cette
  version (ligne de commande ou interface).
- **Fiche d'une caméra, onglet Configuration** : dans l'interface en
  anglais, l'identifiant de la caméra (celui des adresses de republication
  RTSP) était appelé « Username ». Il s'appelle maintenant « Identifiant
  technique » / « Technical identifier », comme dans le formulaire de la
  caméra. Signalé par l'issue #37.
- **Supprimer un point de stockage** (Paramètres → Stockage) : la carte
  affichait « Caméras : aucune », mais la suppression était refusée
  (« utilisé par … ») quand une caméra qui n'enregistre pas le nommait
  encore. Ces caméras perdent maintenant ce nom, et reprennent le point de
  stockage par défaut quand leur enregistrement est réactivé ; les caméras
  qui enregistrent dessus bloquent toujours la suppression.

### Sécurité et maintenance
- **Installation Debian / Proxmox : plus de passage vers root depuis le
  compte `rustnvr`** (trouvé et corrigé par cddu33, PR GitHub #40).
  `install.sh`, lancé en root aussi pour les mises à jour demandées depuis
  l'interface, faisait confiance à des fichiers de `/etc/rustnvr`, un dossier
  que le compte `rustnvr` peut modifier. Quelqu'un capable d'exécuter du code
  sous ce compte (une faille de RustNVR ou de FFmpeg) pouvait devenir root.
  Maintenant :
  - `rustnvr.env` est lu comme systemd le lit (`NOM=valeur`), sans rien
    exécuter ;
  - le serveur des mises à jour est gardé dans
    `/var/lib/rustnvr-update/update.conf`, un dossier de root (l'ancien
    `/etc/rustnvr/update.conf` n'est repris que s'il appartient encore à
    root) ;
  - aucune opération de root ne suit plus un lien symbolique posé à la place
    de `config.toml` ou d'un dossier, et la configuration est vérifiée sous
    le compte `rustnvr`. Un dossier d'enregistrements qui est un lien (vers
    un autre disque) reste accepté.

  La mise à jour qui apporte cette correction passe encore une dernière fois
  par l'ancien `rustnvr-update`.
- Bibliothèques mises à jour (Rust et interface).
- **Conteneur Docker durci** : `compose.yaml` retire au conteneur tous les
  droits spéciaux de Linux (`cap_drop: ALL`) et lui interdit d'en gagner
  (`no-new-privileges`) ; RustNVR n'en a pas besoin. Le système de l'image
  est aussi en lecture seule (`read_only`, `/tmp` en mémoire) : RustNVR
  n'écrit que dans `/config` et `/data`. Reprenez ces lignes si vous avez
  votre propre fichier Compose.
- **Mots de passe chiffrés sur le disque** (au choix) : avec une clé donnée
  par la variable d'environnement `RUSTNVR_SECRET_KEY` (16 caractères au
  moins) ou un fichier (`RUSTNVR_SECRET_KEY_FILE`, un secret Docker), les
  mots de passe, jetons et phrases secrètes des fichiers écrits par
  l'interface (`*.ui.toml`) sont chiffrés ; ceux déjà là le sont au
  démarrage suivant. Une copie du dossier de configuration ne contient plus
  aucun mot de passe en clair. Sans clé, rien ne change. Les sauvegardes
  les gardent en clair dans leur propre chiffrement, pour se restaurer
  partout.
- Guide pour contribuer (`CONTRIBUTING.md`), code de conduite et formulaires
  d'issue (bug, idée) sur GitHub.

## 2026.12.01 (2026-12-09)

### Nouveautés
- **Redémarrer ou arrêter RustNVR depuis l'interface** : Paramètres →
  Système (administrateurs). Les enregistrements en cours se terminent
  proprement ; systemd ou Docker relance RustNVR après un redémarrage.
  « Arrêter » n'est proposé que hors Docker (le conteneur repartirait) ; dans
  Home Assistant, l'app se gère depuis Home Assistant.
- **Moins de faux mouvements la nuit**, deux cases dans l'onglet Détection
  de chaque caméra :
  - « **Ignorer les petites taches** (pluie, neige, insectes, feuilles) » :
    seuls comptent les changements d'un seul tenant assez grands ; sur une
    vraie nuit, le tas de branches du jardin ne déclenche plus, une
    personne qui passe toujours ;
  - « **Seulement si l'IA reconnaît un objet** » : un mouvement où l'IA ne
    voit rien (fil d'araignée devant l'objectif, insecte, ombre) ne fait
    ni notification ni événement ; l'enregistrement démarre quand même.
- **IA sur une carte NVIDIA (CUDA), en test** : Paramètres → Intelligence
  artificielle → Calcul → « Télécharger CUDA » (≈ 1,5 Go depuis les paquets
  de Microsoft et NVIDIA, rien n'est livré avec RustNVR) ; en
  « Automatique », la carte passe avant la puce Intel. Carte Turing ou plus
  récente, pilote 580 ou plus récent sur la machine (Docker : `gpus: all`).
  D'après la PR #22 de cddu33 ; ⚠ pas encore essayé sur une vraie carte.
- **Plaques dans « Rejouer l'IA »** : avec « Lire les plaques », le rejeu
  lit aussi la plaque des véhicules trouvés (« Voiture 64 % (AB123CD) »), sur
  l'image gardée (flux secondaire : moins de plaques lues qu'en direct).
- **Masquer une caméra de la vue d'ensemble** (bouton « œil » à côté de la
  poignée de chaque vignette, administrateurs), par exemple le second
  objectif d'une Reolink TrackMix qui ne fait que zoomer : le choix vaut
  pour tous les appareils, la caméra continue d'enregistrer et reste dans
  Lecture, Vidéos, Événements, les notifications et le mur d'écrans. Un lien
  en bas de l'accueil les réaffiche (demandé par alju sur HACF).
- **Ce que l'IA voit, à côté de « REC »** : pendant un mouvement, un petit
  personnage, une voiture, un chien, un chat… sur la vignette et la page de
  la caméra, dès que l'IA reconnaît cet objet.
- **Nombre de personnes dans Home Assistant** : un capteur « Personnes » par
  caméra (`<préfixe>/<caméra>/person_count`), le nombre de personnes vues
  pendant le mouvement en cours.
- **Trajets à plus de deux caméras même quand la caméra du milieu ne
  reconnaît personne** : un simple mouvement sur elle, dans les délais des
  flèches, relie les deux caméras où la personne a été vue (Sonnette →
  Garage → Jardin).

### Changements
- **Apps Home Assistant** : l'ancienne copie de « RustNVR Proxy » n'est plus
  dans ce dépôt. Si vous aviez ajouté `https://github.com/Guiyomee/RustNVR`
  au magasin d'apps de Home Assistant, remplacez-le par
  `https://github.com/Guiyomee/RustNVR-HomeAssistant`, qui contient « RustNVR »
  et « RustNVR Proxy » (la version 1.2.0 le signalait déjà).

### Corrections
- **Sécurité : serde_json 1.0.157** (lecture du JSON) : corrige deux failles
  publiées le 06/12 (RUSTSEC-2026-0649 et RUSTSEC-2026-0650 : un JSON
  très imbriqué pouvait faire déborder la pile et arrêter RustNVR).
- **Vidéo des trajets avec une caméra qui annonce un micro sans son** :
  quand une caméra (ici un EZVIZ) déclare une piste son mais n'envoie
  jamais de son, la vidéo d'un trajet qui passait aussi par une caméra avec
  du son attendait ce son en gardant toutes les images en mémoire (1,5 Go
  en quelques secondes) et était arrêtée faute de mémoire : la notification
  partait sans vidéo, et l'export d'un trajet pouvait échouer de même.
  Cette caméra est maintenant traitée comme sans son (silence).
- **La détection de mouvement ne grossit plus avec le temps** : le FFmpeg
  qui lit l'image de chaque caméra gardait un peu de mémoire pour chaque
  image lue (≈ 2,7 Mo par heure et par caméra : 18 Mo au départ, 72 Mo
  après 20 h). Il est désormais remplacé par un neuf toutes les heures, sur
  une image clé, sans trou dans la détection ni réapprentissage du fond.
- **≈ 100 Mo de mémoire en moins avec l'IA sur la puce Intel ou une carte
  NVIDIA** : ONNX Runtime gardait une seconde copie des poids du modèle,
  préparée pour ses propres calculs sur le processeur, qui ne servait pas
  quand la puce fait le travail (YOLOX-m avec OpenVINO : 417 → 313 Mo,
  même vitesse).
- **Une caméra en pause n'est plus « hors ligne »** : la barre du haut
  passait à « Dégradé · 3 / 5 caméras » dès qu'on mettait une caméra en
  pause ; elle dit maintenant « Opérationnel · 3 / 3 caméras · 2 en pause »,
  et « Dégradé » reste pour les vraies pannes. Dans Caméras, son
  enregistrement dit « En pause » au lieu de « Interrompu ».
- **Le stockage ne parcourt plus tout le NAS chaque minute** : la barre du
  haut demande les chiffres du stockage toutes les minutes, et le serveur
  mesurait alors chaque fichier vidéo (≈ 5 s pour 90 000 fichiers sur un
  NAS, disques réveillés) ; il les lit maintenant dans l'index des
  enregistrements. Sans base de données, les chiffres sont gardés 5 min.
- **Trajets : une caméra supprimée ne bloque plus la page** : les flèches
  vers une caméra supprimée faisaient refuser chaque enregistrement des
  trajets (« caméra inconnue ») ; elles ne sont plus affichées.
- **Stockage : « plein dans N j » tient compte de la conservation** : un
  disque dont la conservation libère la place au rythme où il se remplit est
  dit « stable » au lieu d'annoncer une date (le NAS gardé 20 jours affichait
  « plein dans ≈ 9 j ») ; un disque où aucune caméra n'enregistre n'a plus
  d'estimation.
- **Export et protection, jours de changement d'heure** : la fin d'un
  extrait est bornée à 23:59:59 du jour choisi, même les jours de 23 ou
  25 heures.
- **Son dans un format non pris en charge : le journal le dit** : quand
  « Enregistrer le son » est coché mais que la caméra envoie son son dans un
  format que RustNVR n'enregistre pas encore (G.726, ADPCM… sur certaines
  V380), le journal nomme ce format au lieu de faire comme si la caméra
  n'avait pas de son ; la vidéo s'enregistre toujours, sans le son.
- **« Analyser de nouveau » garde le seuil de l'image** : le rejeu de l'IA
  sur une image gardée appliquait le seuil de confiance de l'heure du rejeu,
  et le seuil de nuit dès que la vision de nuit de la caméra n'était pas
  connue ; une voiture vue à 51 % de nuit par une caméra filmant en couleur
  pouvait disparaître au rejeu. Il prend maintenant l'heure de l'image et
  l'état de la vision de nuit noté avec elle (images gardées à partir de
  cette version ; les plus anciennes suivent les heures de nuit).
- **Enregistrement continu malgré un NVR qui recule son horloge** : quand
  l'horodatage d'une image recule un peu (2 s au plus), comme le font
  certains NVR Dahua qui relaient une caméra d'une autre marque, l'image est
  recalée au lieu de couper le fichier ; avant, jusqu'à 2 s de vidéo étaient
  perdues à chaque fois. Un recul plus grand coupe toujours le fichier, et
  le journal donne maintenant sa valeur (`step_ms`).
- **Direct H.265 converti sur la puce graphique** : il ne repasse plus sur
  le processeur au démarrage (« Could not find ref with POC 0 ») ; les images
  qui renvoient avant le point de départ sont laissées de côté. Et quand la
  puce n'arrive vraiment pas à décoder un flux H.265, c'est le processeur
  qui décode et la puce qui garde l'encodage, la partie lourde ; avant, toute
  la conversion repartait sur le processeur.
- **Zones de détection, lignes de passage et masques sur toute l'image** :
  sur une caméra qui n'est pas en 16:9 (double objectif très large comme la
  Reolink Duo 2V, sonnette en 4:3), l'éditeur coupait les côtés ou le haut
  et le bas de l'image. Il montre maintenant l'image entière. Les zones déjà
  dessinées sur ces caméras apparaissent là où la détection les a toujours
  appliquées : un coup d'œil pour les vérifier.
- **Son du direct** : le bouton du son marche aussi sur le mur d'images et
  les vignettes de l'accueil ; avant, il ramenait au mur ou ouvrait la
  caméra au lieu d'activer le son. Le bouton est aussi plus grand, plus
  facile à toucher sur une tablette.
- **Refus d'un reverse proxy** : quand un proxy ou un pare-feu placé devant
  RustNVR refuse une requête (souvent une suppression, méthode DELETE),
  l'interface le dit au lieu d'un simple « Erreur HTTP 403 ».
- **Retours des testeurs de la bêta** :
  - **Accueil** : quand toutes les caméras sont masquées (une seule caméra
    masquée, par exemple), l'accueil le dit et propose de les afficher, au
    lieu de « Aucune caméra activée » ; le bouton « N caméras masquées » est
    maintenant dans la barre au-dessus des vignettes, bien visible ;
  - **Statistiques** : recliquer sur la période déjà choisie ne laisse plus
    le graphique sur « Chargement… ».
- **Recherche de caméras** : quand ONVIF refuse le mot de passe (fréquent
  sur les enregistreurs Dahua, où ONVIF a ses propres comptes), les adresses
  RTSP habituelles sont quand même essayées ; les sonnettes Doorbird sont
  reconnues (`/mpeg/media.amp`). D'après un retour du forum HACF.
- **RustNVR ne s'arrête plus par manque de mémoire après un trajet** : la
  vidéo d'un trajet (notification, export) ouvrait toutes ses caméras dans
  un seul FFmpeg, qui gardait en mémoire les images des suivantes (jusqu'à
  1,7 Go, tué dans un conteneur de 2 Go) ; chaque caméra est maintenant
  convertie seule, puis les morceaux sont recollés (≈ 220 Mo au plus). Et
  si le système tue un FFmpeg (clip, time-lapse, conversion), seul ce
  travail échoue : le service ne s'arrête plus en entier (`OOMPolicy=continue`).
- **Lecture : choisir une date** affiche de nouveau la vidéo du jour (le
  dernier enregistrement de la journée) ; il fallait passer par un
  événement.
- **Lecture accélérée (×4, ×8)** : la vidéo ne revient plus en arrière
  par à-coups et l'heure affichée suit l'image ; les autres caméras d'une
  lecture côte à côte ne sont plus recalées sans arrêt.
- **Sécurité** : un compte limité à certaines caméras ne voit plus les
  identifiants des autres dans l'ordre des caméras et le mur d'écrans ;
  bibliothèques mises à jour (`curve25519-dalek` 5.1.0 pour les envois
  SFTP, RUSTSEC-2026-0620 ; `ruzstd` 0.9.1 pour le pilote Intel,
  RUSTSEC-2026-0344 ; `vite` 8.4, `lucide-react` 1.85).
- **Accents dans les noms de positions PTZ** : une caméra qui renvoie
  « entrÃ©e » au lieu d'« entrée » (EZVIZ, Reolink TrackMix : elle lit nos
  caractères comme du Latin-1) s'affiche de nouveau correctement (signalé
  par alju sur HACF).
- **Événements** : la carte d'un événement avec une plaque lue ne déborde
  plus sur la suivante ; la plaque et son propriétaire ont leur propre ligne
  (issue #23, merci à jyvern).

## 2026.11.12 (2026-11-28)

### Nouveautés
- **IA sur Google Coral** (Edge TPU, clé USB ou carte PCIe / M.2), sans
  CodeProject.AI ni autre programme — contribution de **cddu33** : nouveau
  fournisseur « Google Coral » dans Paramètres → Intelligence artificielle,
  avec le modèle SSDLite MobileDet de Frigate à télécharger (empreinte
  vérifiée), les Coral vus par RustNVR et s'il a le droit de les ouvrir.
  TensorFlow Lite 2.17.1 et libedgetpu sont livrés dans l'archive Debian /
  Proxmox et l'image Docker, qui contient aussi maintenant ONNX Runtime
  (2 à 4 fois plus rapide que tract). Un Coral débranché est rouvert tout
  seul une fois rebranché. Proxmox : `rustnvr-lxc.sh --coral` le transmet au
  conteneur. Voir docs/AI.md. **Depuis une version précédente, lancez
  `rustnvr-update` deux fois** : la première fois, c'est l'ancien script de
  mise à jour qui tourne, et il ne connaît pas encore les bibliothèques du
  Coral.
- **Reconnaissance d'objets sur la puce graphique Intel** (OpenVINO) :
  Paramètres → Intelligence artificielle → « Calcul ». Sur un processeur
  Intel de 6e génération ou plus (mini-PC, NUC, N100…), l'IA intégrée va
  deux fois plus vite environ et laisse le processeur libre (YOLOX-m :
  180 ms au lieu de 446 ms sur une puce HD 530). Un bouton télécharge
  OpenVINO et, si la machine ne l'a pas, le pilote de calcul d'Intel, dans le
  dossier de données : rien à installer, y compris sous Debian 13 et dans
  Docker. Il faut que RustNVR voie la puce (`/dev/dri`) ; sinon, le calcul
  reste sur le processeur. Réglage « Calcul » : **Automatique** par défaut (la puce dès
  qu'elle est prête, idée reprise de cddu33), ou « Processeur seulement ».
  Une nouvelle version de RustNVR propose la mise à jour d'OpenVINO et du
  pilote quand elle en fixe de plus récents.

- **Statistiques** (Paramètres → Statistiques) : ce que consomment RustNVR
  et chaque caméra sur la dernière heure, les dernières 24 heures ou les
  7 derniers jours — processeur, mémoire, puce graphique, débit reçu,
  analyses d'IA — avec la moyenne, le **pic** et son heure. Pratique pour
  voir quelle caméra coûte le plus, ou ce que change un réglage.

### Changements
- CodeProject.AI et DeepStack restent pris en charge mais sont signalés
  comme plus mis à jour (depuis décembre 2024 et 2022) ; pour une puce
  Intel, la reconnaissance intégrée est conseillée.
- Un téléchargement (modèle, OpenVINO) qui ne trouve pas le serveur est
  réessayé une fois, quelques secondes plus tard.
- **Puce graphique perdue puis retrouvée sans redémarrer** : la
  reconnaissance passe d'elle-même sur le processeur quand la puce Intel ne
  répond plus, et y revient quand elle répond de nouveau (essai toutes les
  10 min) ; une carte donnée à RustNVR après son démarrage sert aux
  conversions vidéo sans redémarrage.

## 2026.11.11 (2026-11-28)

### Nouveautés
- **ARM 64 bits** (Raspberry Pi 4 et 5, autres cartes ARM) : une archive
  `linux-aarch64` pour Debian et Raspberry Pi OS (même `install.sh`), une
  image Docker pour arm64 en plus d'amd64, et le script Proxmox sur un hôte
  ARM.
- **Page Vidéos** : les enregistrements d'une caméra jour par jour, en
  vignettes (durée, taille, nombre d'événements, cadenas si protégés), à
  regarder en grand ou à ouvrir dans Lecture.
- **Supprimer à la main** (administrateurs, avec confirmation) : une
  corbeille sur chaque vignette au survol, dans Vidéos, Images et
  Événements, et « Supprimer » (touche Suppr) dans la vidéo ou l'image
  ouverte. Supprimer un événement garde sa vidéo. Les périodes protégées ne
  se suppriment pas.
- **Lecture des plaques d'immatriculation** (facultative, Paramètres →
  Intelligence artificielle) : quand une voiture, un camion, un bus ou une
  moto est reconnu, RustNVR lit sa plaque sur une image du flux principal,
  avec deux petits modèles à télécharger (licence MIT). La plaque s'affiche
  dans l'événement, part dans MQTT et les webhooks (`{plaque}`), et se
  cherche dans Événements → « Plaque ». Une plaque n'est gardée que si elle
  est lue avec une grande confiance. **Plaques connues** : une plaque peut
  porter un nom (« Voiture de Paul »), affiché avec elle dans l'événement,
  MQTT (`plate_owner`) et les notifications.
- **App Home Assistant « RustNVR »** : RustNVR tourne directement dans Home
  Assistant OS (x86-64), interface dans la barre latérale, enregistrements
  dans `/media/rustnvr`, MQTT branché tout seul sur Mosquitto (ou sur un
  autre broker, dans l'onglet Configuration de l'app).
- **Les apps Home Assistant ont leur propre dépôt**,
  [RustNVR-HomeAssistant](https://github.com/Guiyomee/RustNVR-HomeAssistant) :
  « RustNVR » et « RustNVR Proxy ». Pour le Proxy déjà installé : ajoutez ce
  dépôt, installez « RustNVR Proxy » depuis lui avec les mêmes options, puis
  désinstallez l'ancienne (sa version 1.2.0 le rappelle).

### Améliorations
- **Nouvelle apparence** « salle de contrôle » : fonds presque noirs,
  barre latérale en rail d'icônes, barre du haut avec l'heure, l'état en
  pastille et les mesures ; boutons, sélection et liens dans le cuivre du
  logo. Vue d'ensemble réorganisée : caméras en grandes vignettes (nom et
  badges sur l'image, cadre jaune pendant un mouvement) et activité 24 h à
  gauche, événements avec filtres (personne, véhicule, animal, mouvement)
  et stockage à droite.
- **Couleur au choix** (Paramètres → Général → Couleur) : six couleurs ou
  une couleur libre, retenue par chaque navigateur et ajustée au thème pour
  rester lisible.
- **Sur téléphone** : barre de navigation en bas (Accueil, Événements,
  Lecture, Plus pour le reste) ; la vue d'ensemble montre une caméra en
  grand en direct et les autres en petites images (touchez-en une pour
  l'afficher en grand), puis les événements du jour.
- **Page Lecture réorganisée** : jour, caméras et boutons (Signet,
  Protéger, Exporter MP4) sur une ligne ; à côté des vidéos, la liste des
  événements de la période affichée (un clic fait partir toutes les
  caméras 5 s avant) ; « Événement suivant » au lieu des segments ; zoom
  jusqu'à 10 min ; sur téléphone, vidéos sur deux colonnes.
- Bibliothèques à jour (jiff 1.0, russh-sftp 4, qrcode 0.15, sqlx 0.9.1…).

### Corrections
- **Image masquée par une main reconnue** : la lumière qui passe entre les
  doigts rendait l'image floue mais pas uniforme, et l'alerte « image
  masquée » ne venait jamais. RustNVR regarde maintenant aussi le détail de
  l'image (la différence entre pixels voisins), qui s'effondre d'un coup.
- **Le son revient tout seul** quand une caméra s'est connectée sans piste
  son (caméras EZVIZ qui sortent de veille après RustNVR) : RustNVR vérifie
  de temps en temps, sans couper l'enregistrement, si la caméra propose de
  nouveau le son, et se reconnecte dès qu'elle le fait.

### Sécurité
- Un jeton d'API en lecture seule voit les webhooks sans leurs secrets :
  l'adresse garde seulement son hôte (`https://discord.com/•••`) et le jeton
  ntfy ou Telegram est masqué.
- Le compteur d'échecs de connexion a une taille maximale : une avalanche
  de noms d'utilisateur inventés ne peut plus remplir la mémoire.
- Les réponses des serveurs extérieurs (webhooks, IA HTTP, vérification de
  mise à jour, caméras ONVIF) sont lues avec une taille maximale.

## 2026.11.10 (2026-11-20)

### Licence
- **RustNVR passe sous la licence PolyForm Noncommercial 1.0.0** (fichier
  `LICENSE`) : toujours gratuit pour tout usage non commercial (maison,
  homelab, associations, enseignement), mais un usage commercial (vente,
  service payant, entreprise, produit) demande l'accord de l'auteur. Les
  versions jusqu'à la 2026.11.09 restent sous MIT ou Apache 2.0.

### Nouveautés
- **Double authentification** : en plus du mot de passe, un code à 6
  chiffres d'une application d'authentification (Google Authenticator,
  Aegis, 2FAS…), activé par chaque compte dans Paramètres → Utilisateurs,
  avec 10 codes de secours. Un administrateur peut la retirer d'un compte
  (téléphone perdu), et `reset-password` aussi.
- **Jetons d'API** : un script, une tablette ou Home Assistant se connecte
  avec un jeton (en lecture seule ou complet) au lieu du mot de passe ; la
  liste montre leur dernière utilisation, on les révoque d'un clic.
- **Mise à jour en un clic** (Debian, Proxmox) : À propos → Mises à jour →
  « Mettre à jour vers … ». Un service séparé, en root, télécharge la version,
  vérifie son empreinte, l'installe et redémarre RustNVR ; la page se
  recharge toute seule. Ce service est installé par une mise à jour à la
  main faite avec le `rustnvr-update` de cette version ou d'une plus
  récente : depuis la 2026.11.09, il en faut donc une seconde, qui
  réinstalle la version en place (la commande exacte est affichée dans À
  propos). Sous Docker, les commandes à lancer restent affichées.
- **Bandeau « mis à jour »** : après une mise à jour (bouton, à la main ou
  Docker), un bandeau vert « RustNVR a été mis à jour : … → … » s'affiche
  une fois, avec un lien vers les nouveautés ; la cloche le note aussi.
- **Time-lapse quotidien** : une case par caméra (onglet Détection) ; chaque
  nuit, une vidéo d'environ 48 s de la veille (une image par minute, masques
  appliqués, 720p), gardée 30 jours à côté des enregistrements. Dans
  l'onglet Enregistrements de la caméra : lecture, téléchargement,
  « Préparer » pour un autre jour, l'avancement dans la liste (« En
  attente », « En préparation… 42 % » avec une barre), un bouton pour
  l'arrêter et un autre pour supprimer une vidéo faite.
- **Trajets entre caméras** (Paramètres → Trajets) : on indique quelle
  caméra peut suivre quelle autre (Sonnette → Entrée → Salon, avec un délai
  maximal). Quand l'IA reconnaît la même sorte d'objet sur une caméra puis
  sur la suivante (même si elle reconnaît la personne plus tard sur la
  première), les événements forment un seul trajet : une seule carte
  dans Événements, relue caméras côte à côte dans Lecture. Il faut l'IA.
  Au choix pour chaque notification (« Regrouper les trajets ») : la
  première caméra prévient, les suivantes se taisent, et un seul message
  résume le trajet à la fin, avec sa vidéo (les caméras à la suite, bandeau
  « caméra · heure », avec le son des caméras qui en ont) ; il part dès qu'une des caméras du trajet n'a pas
  ses notifications coupées. MQTT : `<préfixe>/journey`. Un bouton « Exporter »
  fait un seul MP4 du trajet.
- **Photo pleine résolution de la caméra** (au choix, onglet Détection) :
  l'image des événements (vignette, IA, notifications, images gardées) est
  demandée à la caméra elle-même par ONVIF, en pleine définition (1280 px,
  1920 px ou taille d'origine, au choix ; masques appliqués), au lieu d'une
  image du sous-flux. Si la
  caméra ne la donne pas en 3 s, l'image habituelle est prise. Un bouton
  « Essayer » montre la photo, sa taille et son temps. Il faut le port
  ONVIF de la caméra.
- **L'IA continue de regarder pendant un mouvement long** : pluie, vent ou
  phares peuvent faire durer un mouvement de longues minutes ; elle ne
  s'arrête plus après les premières images, mais en analyse une toutes les
  30 s tant qu'il dure (réglable : 30 s, 1 min ou plus du tout, Paramètres
  → Intelligence artificielle). Quelqu'un qui passe pendant ce temps est
  reconnu : alerte « personne » et trajet.
- **Image figée ou masquée** : une caméra qui envoie encore son flux mais
  dont l'image ne change plus depuis 5 min (caméra bloquée), ou devenue
  d'un coup uniforme depuis 1 min (objectif couvert, caméra masquée,
  lumière éteinte), est signalée comme une caméra hors ligne (notification
  « Caméra », badge sur la fiche), puis « rétablie ». La nuit qui tombe
  n'est pas signalée. Vu par la détection de mouvement, pendant qu'elle
  tourne ; une case par caméra pour s'en passer (onglet Détection).
- **IA en panne** : un nouveau type de notification prévient quand la
  reconnaissance d'objets échoue 3 fois de suite (serveur d'IA arrêté,
  modèle illisible), puis quand elle remarche ; Paramètres → Intelligence
  artificielle affiche aussi les échecs. À cocher dans chaque webhook.
- **Sauvegarde automatique** (Paramètres → Sauvegarde) : la sauvegarde
  chiffrée de la configuration, faite toute seule chaque jour, semaine…
  dans le dossier `.rustnvr-backups` du stockage choisi (le NAS de
  préférence), en gardant les dernières ; un bouton « Sauvegarder
  maintenant ». La phrase secrète est enregistrée sur le serveur.
- La sauvegarde de configuration garde aussi les flèches des trajets et
  les réglages du mur, et les réglages de la sauvegarde automatique.
- La base de données est migrée au premier démarrage : une version plus
  ancienne ne pourra plus la rouvrir.

### Corrections
- Time-lapse : avec FFmpeg 6.1 (Ubuntu 24.04), la vidéo d'une journée
  durait une vingtaine de minutes au lieu d'environ 48 s, chaque image
  répétée 30 fois. Le débit est maintenant fixé dans le filtre : 48 s avec
  FFmpeg 5.1, 6.1 et 7.1.

### Améliorations
- Sécurité : bibliothèque `url` mise à jour (2.5.9, RUSTSEC-2026-0592,
  dépassement de pile sur des adresses `blob:` imbriquées ; pas exploitable
  dans RustNVR, qui n'utilise pas la fonction concernée).
- **IA intégrée 2 à 4 fois plus rapide** : la reconnaissance d'objets tourne
  avec **ONNX Runtime** (bibliothèque officielle de Microsoft, livrée dans
  l'archive Debian / Proxmox) au lieu de tract, sur le même processeur et
  avec les mêmes résultats : YOLOX-m passe de 1,25 s à 0,31 s par image sur
  un i5-6500. Paramètres → IA indique le moteur (« CPU · ONNX Runtime »).
  Sans la bibliothèque (image Docker pour l'instant), rien ne change : tract
  reste utilisé. Elle prend les cœurs que RustNVR a le droit d'utiliser
  (limite d'un conteneur ou d'un LXC comprise : 0,8 s avec 2 cœurs, 0,3 s
  avec 4) ; `RUSTNVR_AI_THREADS` en fixe le nombre (par exemple pour laisser
  un cœur libre sur un Raspberry Pi).
- Le journal note chaque notification envoyée (webhook, type de message,
  titre, réponse du serveur), pas seulement les échecs : on peut vérifier
  après coup qu'une notification est bien partie. Jamais l'adresse du
  webhook.

## 2026.11.09 (2026-11-18)

### Nouveautés
- **Couper les notifications d'une caméra** sans toucher à son
  enregistrement : fiche de la caméra → Détection → « Envoyer les
  notifications de cette caméra », ou l'interrupteur « Notifications » de la
  caméra dans Home Assistant. Une automatisation peut ainsi couper le garage
  quand quelqu'un est à la maison et garder la sonnette. Les pannes sont
  toujours signalées.
- **Mur d'écrans** : toucher une caméra l'affiche seule, en grand et avec son
  son ; la toucher encore, Échap ou « retour » ramène au mur. Merci
  Warrior1300 pour l'idée !
- **Mur d'écrans, réglage général** : les caméras affichées, le nombre par
  ligne et l'agrandissement (bouton ⚙ du mur) sont maintenant gardés sur le
  serveur et valent pour tous les écrans, le panneau Home Assistant compris.
  Un administrateur les change ; une adresse avec ses propres réglages (favori
  d'une tablette) les garde pour cet écran. La base de données est migrée au
  premier démarrage : une version plus ancienne ne pourra plus la rouvrir.
- **Page d'accueil au choix** (Paramètres → Général) : un navigateur peut
  ouvrir RustNVR directement sur le mur d'écrans, les événements, les images
  ou la lecture, par exemple pour un écran réservé au mur. Le choix est
  gardé par ce navigateur ; le menu « Vue d'ensemble » y mène toujours.
- **App Home Assistant « RustNVR Proxy » 1.1.0** (publiée à part le
  2026-11-17, elle marche avec la 2026.11.08) : option `page` pour la
  page ouverte par le panneau, et panneau visible aussi par les comptes Home
  Assistant qui ne sont pas administrateurs. L'app ne l'ouvre que si RustNVR
  demande une connexion : chacun a les droits de son compte RustNVR (par
  exemple « lecteur »). Option `users` pour n'autoriser que certains comptes.
  **Si RustNVR n'a aucun compte**, le panneau reste fermé après la mise à
  jour de l'app, le temps d'en créer un.

### Corrections
- **Page Stockage** : la carte « Disque des enregistrements » montrait le
  disque du dossier local même quand les caméras enregistrent sur un NAS
  par défaut (par exemple 643 Go de vidéos sur un disque de 7,8 Go). Elle
  montre maintenant le point de stockage par défaut, comme la vue
  d'ensemble : son disque, ses vidéos et son autonomie.
- **TP-Link Tapo C200 (ancienne version)** : son flux H.264 contient des
  zéros que la norme interdit ; RustNVR coupait la session toutes les
  quelques secondes (« invalid sequence 00 00 00 21 »), d'où des segments de
  4 à 8 s et des trous. Ces zéros sont maintenant gardés tels quels, comme le
  fait FFmpeg (copie corrigée de Retina dans `crates/retina`, voir
  `PATCH.md`). Merci stefsec pour l'analyse !
- **Son à travers go2rtc** : go2rtc donne un nouvel identifiant de session à
  chaque piste ; RustNVR refusait la piste audio (« session id changed »). Il
  garde maintenant le premier, comme FFmpeg.

## 2026.11.08 (2026-11-13)

### Nouveautés
- **Interface dans Home Assistant** (ingress) : RustNVR s'affiche dans la
  barre latérale de Home Assistant grâce à la nouvelle app « RustNVR Proxy »
  (dossier `homeassistant/` ; ce dépôt s'ajoute tel quel au magasin d'apps).
  RustNVR lit le préfixe `X-Ingress-Path` et l'applique à ses fichiers, à
  son API et à ses liens, et accepte d'être affiché dans une page de Home
  Assistant (même origine seulement). Voir
  [le wiki](https://github.com/Guiyomee/RustNVR/wiki/FR-Home-Assistant).
  Merci cddu33 (#11) !
- **IA plus exigeante quand la caméra est en vision nocturne** (Paramètres →
  IA → « Plus exigeante la nuit ») : au lieu d'heures fixes, le seuil de nuit
  suit chaque caméra dès qu'elle passe en noir et blanc, y compris un jour
  sombre ou dans un garage.
- **Flèches PTZ dans Home Assistant** : boutons « PTZ gauche / droite / haut
  / bas / zoom avant / zoom arrière » pour chaque caméra motorisée, à mettre
  sur un tableau de bord ou dans une automatisation (« tourne vers le portail
  quand on sonne »), en plus du choix des positions enregistrées.
- **Ordre des caméras commun à tous les appareils** : l'ordre choisi en
  glissant les vignettes de la vue d'ensemble est gardé par RustNVR, et non
  plus par chaque navigateur ; ordinateur, téléphone et tous les comptes le
  retrouvent, sur toutes les pages. Seuls les administrateurs le changent ;
  l'ordre déjà choisi dans votre navigateur est repris. Le nombre de
  caméras par ligne reste propre à chaque appareil.
- **Vidéo dans les notifications** (Paramètres → Webhooks, Discord, ntfy et
  Telegram : « Envoyer aussi une courte vidéo ») : quelques secondes de
  l'événement (de 2 s avant à 15 s au plus), en second message environ une
  minute après, le temps que l'enregistrement soit fini ; légère (H.264,
  480 lignes) et masques de confidentialité compris.
- **Recherche dans les événements** : jusqu'à 30 jours d'un coup, par
  objet reconnu et par zone (choisissez une caméra pour filtrer ses zones),
  la recherche étant faite par RustNVR. Sur la timeline, les événements avec
  un objet reconnu sont marqués en vert et nommés (« Personne »), et leur
  vignette s'affiche au survol.
- **Programmation horaire** : la détection d'une caméra (onglet Détection →
  « Programmation ») et les notifications d'un webhook ne fonctionnent que
  les jours et aux heures choisis (par exemple la nuit, ou le week-end). En
  dehors, pas d'événement ni de notification, et une caméra « sur
  mouvement » n'enregistre pas, et la détection s'arrête (aucun calcul) ;
  l'enregistrement continu et les pannes ne changent pas.
- **Signets sur la timeline** (Lecture → « Signet ») : notez un moment
  (« livraison colis ») ; il apparaît sur la timeline et dans la liste
  « Signets du jour », d'où « Lire » y revient, sur tous les appareils.

### Corrections
- **Coupure du NAS** : le segment en cours quand le NAS tombe n'est plus
  perdu. Ses dernières secondes continuent sur le disque local, et ce qui
  était déjà sur le NAS est récupéré quelques minutes après son retour, sans
  attendre le prochain redémarrage de RustNVR.
- **Arrêt brutal** (coupure de courant, plantage) : un événement en cours se
  termine au dernier moment où RustNVR tournait (à 15 s près), et non plus à
  son début (durée nulle).
- La lecture d'une période (playlist HLS) désigne ses fichiers par des
  adresses relatives : elle fonctionne aussi derrière un préfixe.
- Derrière un proxy en HTTP (Home Assistant sur `http://…:8123` avec
  « RustNVR Proxy »), un RustNVR en HTTPS marquait son cookie de session
  `Secure` : le navigateur le refusait et l'interface restait sur la page de
  connexion. Le cookie suit maintenant le protocole du navigateur
  (`X-Forwarded-Proto`).
- L'image Docker de la 2026.11.07 n'avait pas été publiée sur GitHub : le
  contrôle du code échouait avec Rust 1.100, sorti entre-temps.

## 2026.11.07 (2026-11-12)

### Nouveautés
- **Fiche de la caméra** (onglet « Informations techniques ») : fabricant,
  modèle, firmware et numéro de série, lus par ONVIF ; Home Assistant les
  affiche aussi sur l'appareil de la caméra.
- **Redémarrer une caméra** par ONVIF, depuis sa page ou un bouton dans Home
  Assistant (port ONVIF réglé, compte administrateur de la caméra).
- **Vision nocturne** : RustNVR voit sur l'image quand une caméra passe en
  infrarouge (noir et blanc), quelle que soit sa marque ; étiquette dans
  l'interface et capteur « Vision nocturne » dans Home Assistant.
- **Mettre une caméra en pause** (page de la caméra, liste des caméras, et
  interrupteur « Caméra active » dans Home Assistant) : plus de connexion,
  d'enregistrement ni de détection jusqu'à la reprise ou au prochain
  redémarrage de RustNVR. Demandé sur le forum HACF.
- **Droits par caméra** (Paramètres → Utilisateurs) : un compte lecteur peut
  être limité à certaines caméras. Les autres n'existent pas pour lui : ni
  direct, ni enregistrements, ni événements, ni images, ni exports. Appliqué
  tout de suite, sans reconnexion.
- **Notifications ntfy et Telegram** (Paramètres → Webhooks) : chaque webhook
  a maintenant un type, choisi en tête du formulaire — webhook JSON, Discord,
  **ntfy** (une notification sur le téléphone, depuis ntfy.sh ou votre propre
  serveur) ou **Telegram** (un message d'un bot). Titre lisible (« Personne ·
  Jardin »), détail et image jointe, pour tous les types d'appel. Les
  webhooks Discord existants sont reconnus tels quels.
- **Notifications personnalisées** (Paramètres → Webhooks → « Personnaliser
  les messages ») : titre et texte au choix pour chaque type d'appel, avec
  des variables (`{objet} devant {camera} à {heure}`), priorité ntfy et
  envoi sans son sur Telegram. Et pour tous les webhooks : **au plus une
  notification toutes les X minutes par caméra**, pour ne pas en recevoir dix
  quand quelqu'un traîne devant la caméra (les pannes passent toujours).
- **Webhook « Erreur d'enregistrement »** : un appel quand l'enregistrement
  d'une caméra échoue (disque plein, erreur d'écriture…), un seul même si
  RustNVR réessaie, puis un autre quand il reprend. Message Discord aussi.
- **Activité des comptes** (Paramètres, administrateurs) : qui s'est connecté,
  depuis quelle adresse, les connexions refusées, et qui a modifié quoi
  (réglages, caméras, comptes, exports). Gardé 180 jours.

### Documentation
- Le guide d'installation et d'utilisation est maintenant le
  **[wiki](https://github.com/Guiyomee/RustNVR/wiki)**, en français et en anglais : Docker, Proxmox,
  Debian / Ubuntu, caméras, stockage, détection et IA, notifications, Home
  Assistant, comptes et sécurité, dépannage. `docs/DOCKER.md`,
  `docs/INSTALLATION.md` et `docs/HOME_ASSISTANT.md` y renvoient.

### Corrections
- La création d'un compte affichait « Réponse du serveur illisible » alors
  que le compte était bien créé.

### Sécurité
- Un compte lecteur n'a plus les pages Caméras et Stockage, et ses
  Paramètres se limitent à l'apparence et à son mot de passe ; le serveur ne
  lui donne plus les réglages (général, MQTT, points de stockage).

## 2026.11.06 (2026-11-11)

### Nouveautés
- **Republication RTSP** (Paramètres → Réseau, désactivée par défaut) : Home
  Assistant, Frigate ou VLC lisent les caméras depuis RustNVR
  (`rtsp://machine:8554/<caméra>`, `/<caméra>/sub` pour le sous-flux) : une
  seule connexion à la caméra. Flux renvoyés tels quels (H.264 / H.265, son
  AAC ou Opus), sans conversion ; RTSP sur TCP. Identifiant et mot de passe
  facultatifs, généraux ou propres à une caméra ; écoute sur `127.0.0.1` par
  défaut. Merci cddu33 (#5) !

### Sécurité
- **Derrière un reverse proxy** : `web.trusted_proxies` déclare le proxy ;
  les échecs de connexion bloquent alors le client réel, et non plus tout le
  monde derrière le proxy.
- `settings.ui.toml` est désormais écrit lisible par son seul propriétaire.
- **Dépendances** : audit automatique (`cargo audit`, `npm audit`) à chaque
  changement et chaque semaine, mises à jour proposées par Dependabot,
  actions GitHub épinglées par empreinte.

### Corrections
- La recherche de caméras ne liste plus la republication RTSP de RustNVR
  comme une caméra.
- **PTZ** : une caméra non motorisée qui a un port ONVIF (sonnette, caméra
  fixe) n'affiche plus de panneau « Pilotage PTZ » en erreur.
- Un sous-flux ajouté (ou remis) à une caméra existante sans retaper le mot
  de passe utilise maintenant celui qui est enregistré, comme le formulaire
  l'annonce (« inchangé ») ; il partait sans mot de passe et la caméra le
  refusait indéfiniment.

### Autres
- Dépendances à jour (jiff, toml, md-5, lucide-react, tailwindcss), proposées
  par Dependabot ; quatre bibliothèques devenues inutiles disparaissent.

## 2026.11.05 (2026-11-09)

### Nouveautés
- **Home Assistant** : sélecteur « Mode d'enregistrement » (continu, sur
  mouvement, arrêté), boutons « Créer un événement » (événement manuel de
  30 s, enregistré même en mode sur mouvement) et « Prendre une capture »
  (image tout de suite, entité « Capture »), interrupteur « Détection (toutes
  les caméras) » pour un mode présent / absent. La pause est affichée dans
  l'interface, avec un bouton pour reprendre.
- **Son dans le direct WebRTC** (« Faible latence ») pour les caméras G.711 ;
  bouton son, coupé au départ.
- **Démo en ligne** sur GitHub Pages (https://guiyomee.github.io/RustNVR/) ;
  l'interface servie par RustNVR n'a plus de mode démo (`?demo=1`).
- **Mises à jour** : le dépôt officiel est vérifié sans rien saisir ; un
  interrupteur dans À propos coupe la vérification. Un autre dépôt se règle
  dans `config.toml`.
- **README** en anglais et en français ; liste détaillée des fonctions dans
  `docs/FONCTIONNALITES.md`, compilation et tests dans `docs/DEVELOPPEMENT.md`.

### Corrections
- **Son G.711** : le direct et la relecture avec le son ne marchaient pas dans
  Chromium (Edge, Chrome).
- **Derrière Nginx Proxy Manager** : le direct est expliqué quand les WebSockets
  ne passent pas (case « Websockets Support ») ; documenté.
- **Port sous 1024** (`--port 80`) : le service peut écouter dessus, et
  `install.sh` vérifie que l'interface répond.
- **Mémoire de l'IA intégrée** : les analyses passent une à une ; YOLOX-l
  617 → 474 Mio.
- **`rustnvr` introuvable** dans `pct enter` / `pct exec` (Proxmox), dont le
  PATH n'a pas `/usr/local/bin` : `install.sh` ajoute des liens dans
  `/usr/bin` (installation neuve ; pour une mise à jour depuis la 2026.11.04,
  à la mise à jour suivante, car c'est le script déjà installé qui la fait).
- **Journal** : une erreur de connexion à une caméra tient sur une ligne (le
  client RTSP ajoutait deux lignes « conn: » et « msg: » sans date ni caméra).
- **PTZ** : une caméra motorisée qui ne gère pas les positions enregistrées
  (Imou Cruiser SE+) n'affichait pas ses flèches ; elle se pilote maintenant,
  sans positions (merci edouardkleinhans, #4).

### Sécurité (audit du 2026-11-08)
- Authentification Basic soumise au même blocage que la page de connexion ;
  calculs de mot de passe limités à quatre à la fois.
- WebSocket refusé depuis une page d'une autre origine.
- Blocage : 5 essais faux par adresse, 20 par compte (un inconnu ne peut plus
  bloquer l'administrateur avec 5 essais).
- En-tête Content-Security-Policy ; un compte lecteur ne voit plus la liste des
  comptes ni les identifiants MQTT, S3, SFTP.
- Certificat auto-signé valable 10 ans ; mots de passe du script LXC par
  variables d'environnement.

### Autres
- Script de release `scripts/release.sh` (export LF, compilation Debian 12,
  tests d'installation et de mise à jour) ; nettoyage du code (dépendances et
  fonctions inutilisées).

## 2026.11.04 (2026-11-08)

- **Son G.711** (PCMU, PCMA) des caméras converti en Opus et enregistré avec la
  vidéo.
- **Script LXC Proxmox** : menu complet (tous les réglages des Proxmox VE
  Helper-Scripts, retour arrière, résumé), réglages enregistrés, partage SMB
  monté sur l'hôte pour les enregistrements (#1).
- **IA plus exigeante la nuit** (seuil et plage horaire).
- **Aperçu d'une webcam USB** dans le formulaire ; commande
  `rustnvr reset-password`.
- Corrections : paquets vidéo mal formés ignorés (Reolink E1), formulaire de
  caméra qui se fermait par erreur, service systemd qui ne pouvait pas écrire
  sur un partage monté, version affichée `2026.11.04`, causes réelles des
  échecs de conversion FFmpeg.

## 2026.11.03 (2026-11-07)

- **Installation sans Docker** : archive précompilée à chaque release,
  `install.sh` et `rustnvr-update` (Debian, Ubuntu).
- **Conteneur LXC Proxmox VE** en une commande (#1).
- **Caméras motorisées** : pilotage PTZ en ONVIF, positions enregistrées (#3).
- **Webcams USB** sans go2rtc ni MediaMTX.
- **Aperçu en direct** au test de connexion d'une caméra.
- Docker : `RUSTNVR_WEB_LISTEN` ; sauvegardes restaurables d'une installation à
  une autre.
- Correction : conversions sur la carte graphique avec les pilotes VAAPI qui
  n'acceptent que la qualité constante (#2).

## 2026.11.02 (2026-11-06)

- **Image Docker publiée** (`ghcr.io/guiyomee/rustnvr`).
- **Passages de ligne** vérifiés par l'IA et comptage des présences.
- **Nouvelles alertes** : passage de ligne, caméra hors ligne / rétablie,
  stockage dégradé (cloche, webhooks, Discord, MQTT).
- **Page Images** et rejeu de l'IA ; les sept modèles YOLOX téléchargeables.
- **Sauvegarde et restauration** de la configuration, chiffrée.
- Changement : avec des zones, un objet reconnu hors de toutes les zones ne
  compte plus.

## 2026.11.01 (2026-11-04)

Première version publiée : enregistrement continu ou sur mouvement des flux
H.264 / H.265 sans réencodage, interface web (direct, relecture, événements,
stockage), détection de mouvement avec zones, reconnaissance d'objets
optionnelle, MQTT et Home Assistant, stockage local, NAS, S3 et SFTP, comptes
administrateur / lecteur, HTTPS intégré.
