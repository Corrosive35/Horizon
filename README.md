# Horizon

[English](README.en.md)

Tableau de bord auto-hébergé pour ranger vos applications et vos raccourcis, et les partager avec d'autres
utilisateurs. Puissant, mais simple : une image, un volume, un port, et tout se règle depuis l'interface.

> Horizon est en tout début de développement (version 0.1, voir le [journal des versions](CHANGELOG.md)). La découverte des conteneurs Docker arrive dans une
> prochaine version.

## Installation

### Docker Compose

```yaml
services:
  horizon:
    image: ghcr.io/corrosive35/horizon:latest
    container_name: horizon
    restart: unless-stopped
    ports:
      - "7480:7480"
    volumes:
      - horizon-data:/data

volumes:
  horizon-data:
```

```bash
docker compose up -d
```

Ouvrez ensuite `http://<adresse-du-serveur>:7480` et créez le compte administrateur. C'est tout.

### Docker

```bash
docker run -d --name horizon -p 7480:7480 -v horizon-data:/data --restart unless-stopped ghcr.io/corrosive35/horizon:latest
```

### Unraid

Installez le gabarit `unraid/horizon.xml` (Community Applications), puis ouvrez la WebUI.

## Utilisation

- **Ajouter une application** : bouton « Modifier », puis « + ». Choisissez l'application dans le catalogue
  (plus de cent soixante-dix : Jellyfin, Unraid, Grafana, mailcow, Dockhand, FreshRSS, slskd…) ou un site connu
  (YouTube, Gmail, Netflix… plus de cent vingt) : nom, icône et adresse sont déjà remplis. La recherche et
  le choix d'une catégorie raccourcissent la liste. Pour n'importe quel autre site, collez son adresse : Horizon
  récupère son nom et son icône.
- **Proposer mes conteneurs** : une fois la tuile Unraid connectée, « + » propose vos conteneurs qui ont une interface
  web et pas encore de tuile, avec leur adresse. Horizon les lit par l'API d'Unraid, sans accès au socket Docker.
- **Flux RSS** : la tuile « RSS » montre les derniers articles de vos sites, jusqu'à huit flux par tuile. Son nom ouvre
  l'adresse de votre choix, ou le site du premier flux.
- **Organiser** : sections et tableaux (onglets). En mode « Modifier », glissez une tuile sur la case de votre choix,
  à côté ou en dessous d'une autre : celles qu'elle rencontre se décalent pour lui laisser la place. Sur écran
  tactile, glissez sa poignée ; au clavier, utilisez les flèches sur la poignée.
- **Taille des tuiles** : tirez le coin d'une tuile pour l'élargir ou l'allonger (jusqu'à 6 colonnes et 6 rangées) ;
  ses voisines se décalent sans changer de taille. Par défaut, la hauteur suit le contenu ; un double-clic sur le coin
  y revient. Réduite en dessous de 1 × 1, une tuile n'affiche plus que son icône (son nom apparaît au survol) : une
  case en accueille quatre.
- **Colonnes** : en mode « Modifier », « Colonnes − + » règle le nombre de colonnes du tableau, le même sur tous vos
  écrans. Sur un grand écran, les tuiles s'élargissent jusqu'à une limite puis le tableau se centre ; sur un portable,
  elles rétrécissent un peu pour garder la disposition ; sur une tablette ou un téléphone, elles se suivent dans
  l'ordre de lecture.
- **Statut** : une pastille verte, rouge ou orange indique si l'application répond (activée d'office pour les
  applications du catalogue et les adresses du réseau local).
- **Données des applications** : pour une application du catalogue, cochez « Afficher des informations sur la
  tuile » et collez sa clé d'API (rien à saisir pour Scrutiny, ni pour Glances, Traefik ou Transmission sans mot de passe) ; la tuile affiche alors ses chiffres utiles (file de téléchargement, requêtes
  bloquées, lectures en cours…). Horizon interroge l'application depuis le serveur, en lecture seule ; la fenêtre
  indique où trouver la clé et comment la limiter au strict nécessaire. Chaque donnée a son rythme : débits, lectures
  en cours et charge du processeur toutes les 10 secondes, files et alertes chaque minute, bibliothèques, stockage et
  calendriers toutes les 5 minutes, flux RSS toutes les 15 minutes.
- **Listes** : Plex, Jellyfin, Emby et Tautulli peuvent montrer qui regarde quoi (titre, personne, progression,
  affiche) ; cette liste est à cocher, car toutes les personnes qui voient la tuile la voient aussi. Sonarr, Radarr et
  Lidarr : sorties des 14 prochains jours. qBittorrent et Transmission : téléchargements et progression. Une tuile en
  hauteur automatique montre cinq lignes ; agrandie, elle les montre toutes.
- **Supervision** : What's Up Docker (images à mettre à jour, vérifications en échec), Beszel (serveurs en ligne,
  processeur, mémoire et disque les plus chargés, alertes déclenchées), Gotify (messages en attente, dont ceux de
  priorité haute), ntfy (dernière notification), Healthchecks et Gatus (contrôles en échec), Netdata et Prometheus
  (alertes, cibles en ligne), PeaNUT (onduleur), Backrest et Kopia (sauvegardes), Jenkins (jobs en échec) ; Dozzle avec
  son statut.
- **Conteneurs** : Dockhand, Arcane et Komodo (en marche, mises à jour, serveurs), Cup (mises à jour), Gluetun (état et
  pays du VPN).
- **Réseau** : Technitium DNS (requêtes, part bloquée), NetBird (machines connectées).
- **Maison** : evcc (solaire, réseau, recharge), Homebridge, Grocy (produits à consommer ou manquants), Tandoor (menu du
  jour), Homebox ; imprimantes 3D avec OctoPrint, Mainsail et Fluidd (état et avancement).
- **Lecture et loisirs** : FreshRSS et Miniflux (articles non lus), Karakeep, Komga, Kavita, RomM, slskd (connexion à
  Soulseek et transferts), Vikunja (tâches à échéance), n8n, changedetection.io, Ollama, Jellystat, PhotoPrism,
  Calibre-Web, Kapowarr, Wizarr, linkding, BookStack, Trilium.
- **Messagerie** : Mail-in-a-Box (vérifications d'état en erreur et en avertissement), Mailpit (messages captés et
  non lus) ; Roundcube, SnappyMail, SOGo, Stalwart et Mailu avec leur statut. Côté sites : Fastmail, Tuta, Yahoo
  Mail, Zoho Mail et OVHcloud, en plus de Gmail, Outlook, Proton Mail et iCloud.
- **GitHub** : avec un jeton d'accès personnel, la tuile GitHub affiche vos notifications non lues, les pull requests
  à relire et celles que vous avez ouvertes, les tickets qui vous sont assignés, et pour un dépôt suivi, le résultat
  de la dernière exécution des Actions et ses étoiles. Forgejo et Gitea affichent aussi la dernière exécution des
  Actions d'un dépôt.
- **Actions** : désactivées par défaut, elles s'activent tuile par tuile et sont réservées aux administrateurs.
  Pi-hole : un interrupteur sur la tuile suspend le blocage 5 min, 30 min, 1 h ou jusqu'à réactivation. Unraid :
  « Tout voir » ouvre le panneau des conteneurs, des VM et des disques, avec démarrer, arrêter et redémarrer
  (confirmation pour arrêter) ; un conteneur qui a une nouvelle image est signalé, et « Mettre à jour » l'installe
  (action à activer à part) ; l'étoile épingle sur la tuile autant de conteneurs, de VM ou de disques que vous le souhaitez,
  avec la durée de fonctionnement des conteneurs et la température des disques. La tuile Unraid peut aussi afficher les
  notifications non lues, l'état du contrôle de parité et celui de l'onduleur ; dans le panneau, « Journal » montre les
  dernières lignes d'un conteneur. TrueNAS : le même panneau pour les
  applications et les VM. Pour ces deux systèmes, une seconde clé réservée aux actions laisse la clé de lecture en
  lecture seule. qBittorrent et Transmission : interrupteur de vitesse réduite ; SABnzbd, Deluge et NZBGet :
  interrupteur de pause. Sonarr, Radarr, Lidarr et Bazarr (recherche des manquants), Jellyfin, Plex, Emby et
  Navidrome (analyse de la bibliothèque), Speedtest Tracker (test de débit) : un bouton sur la tuile lance la
  commande, au plus une fois toutes les 5 minutes.
  Chaque action est notée dans un journal, visible dans la fenêtre de la tuile.
- **Retrouver** : touche `/` (ou Ctrl+K) pour chercher parmi toutes les tuiles. Si aucune ne correspond, Horizon peut
  proposer de chercher sur le web : choisissez le moteur dans Mon compte.
- **Sur votre téléphone** : ouvrez Horizon en HTTPS, puis « Installer l'application » (Android, ordinateur) ou
  « Sur l'écran d'accueil » (iPhone) dans le menu du navigateur.
- **Personnaliser** : menu du compte › Apparence (nom et logo, fond, couleur, taille des tuiles, horloge, ressources du
  serveur). Le nom et le logo remplacent ceux d'Horizon en haut de la page, dans l'onglet et sur la page de connexion. Le
  fond peut être votre image : elle est réduite avant l'envoi, visible des seules personnes qui ont accès au tableau de
  bord, et un voile réglable garde les textes lisibles. La météo se choisit dans Mon compte, ou en mode Modifier depuis la barre sous l'horloge : chaque
  utilisateur a la sienne, les visiteurs n'en ont pas. Cliquez dessus pour les prochains jours, la pluie, le lever et
  le coucher du soleil, la qualité de l'air et les pollens. Elle vient d'[Open-Meteo](https://open-meteo.com),
  interrogé par le serveur avec les coordonnées du lieu choisi.
- **Partager** : menu du compte › Utilisateurs. Créez un compte, Horizon génère un lien d'invitation (valable
  7 jours, utilisable une fois) que vous envoyez à la personne : elle choisit elle-même son mot de passe. Les
  groupes (« Famille », « Médias »…) permettent de réserver un tableau, une section ou une tuile à certaines
  personnes ; chaque compte a aussi son groupe personnel, pour partager avec une seule personne. Le groupe
  « Administrateurs » réunit d'office les comptes administrateurs : une tuile que vous ajoutez lui est réservée
  tant que vous ne choisissez pas une autre visibilité. Un accès sans compte (désactivé par défaut) affiche
  uniquement ce que vous marquez « Public ».
- **Espace de chaque utilisateur** : en mode « Modifier », un utilisateur ajoute ses propres sections et liens,
  visibles de lui seul. Il peut aussi déplacer et redimensionner les tuiles qui lui sont partagées : cette disposition
  ne vaut que pour lui, la vôtre ne change pas. Il ne peut ni modifier ni supprimer ce qui est partagé.
- **Mon compte** : nom affiché, mot de passe, thème clair ou sombre, langue (français, anglais, allemand, espagnol,
  italien, néerlandais, portugais), températures en °C ou en °F, tableau affiché à l'ouverture. Les descriptions du
  catalogue et l'aide pour trouver les clés n'existent qu'en français et en anglais.
- **Sécuriser la connexion** : menu du compte › Mon compte › Sécurité de la connexion.
  - Double authentification : après le mot de passe, Horizon demande le code à 6 chiffres d'une application
    (Aegis, 2FAS, Google Authenticator, Bitwarden…). Gardez les codes de secours en lieu sûr : chacun remplace
    le code une fois si vous n'avez plus votre téléphone.
  - Passkeys : connexion sans mot de passe, par l'empreinte, le visage ou le code de l'appareil, ou par une clé de
    sécurité. Elles demandent d'ouvrir Horizon en HTTPS par un nom de domaine (voir ci-dessous) ; par une adresse
    IP, l'option est masquée et le mot de passe reste disponible.
  - Un administrateur peut retirer la double authentification et les passkeys d'un compte depuis Utilisateurs,
    par exemple après la perte d'un téléphone. Le mot de passe ne change pas.

Les icônes du catalogue viennent de [dashboard-icons](https://github.com/homarr-labs/dashboard-icons) (Apache 2.0).
Les logos restent des marques de leurs propriétaires et servent uniquement à identifier les applications.

## Connexion par Pocket ID, authentik, Keycloak…

Menu du compte › Connexion unique (SSO), réservé aux administrateurs. Horizon accepte un fournisseur OpenID Connect ;
la connexion par mot de passe reste possible.

1. Copiez l'adresse de retour affichée par Horizon (`https://horizon.exemple.fr/api/oidc/callback`).
2. Chez le fournisseur, créez un client avec cette adresse. Pocket ID : page « Clients OIDC ». authentik : une
   application et son fournisseur OAuth2/OpenID.
3. Dans Horizon, indiquez l'adresse de l'émetteur, l'identifiant et le secret du client. Émetteur de Pocket ID : son
   adresse ; d'authentik : `https://auth.exemple.fr/application/o/<application>/` ; de Keycloak :
   `https://auth.exemple.fr/realms/<royaume>`. Horizon vérifie le fournisseur avant de l'activer.

Un compte Horizon existant n'est jamais rattaché d'après son nom ou son adresse e-mail : chacun associe le sien dans Mon
compte › Sécurité de la connexion, ou accepte son invitation avec le fournisseur. Trois options :

- **Créer un compte à la première connexion** : toute personne autorisée par le fournisseur entre sans invitation.
- **Suivre les groupes du fournisseur** : à chaque connexion, la personne rejoint les groupes Horizon qui portent le même
  nom que les siens, et quitte ceux qu'elle n'a plus.
- **Groupe des administrateurs** : ses membres administrent Horizon.

Les deux dernières demandent que le fournisseur transmette la liste `groups`. Une session Horizon dure 30 jours :
désactiver une personne chez le fournisseur ne la déconnecte pas. Pour lui fermer l'accès tout de suite, désactivez aussi
son compte dans Utilisateurs.

## Derrière un reverse proxy

Horizon fonctionne en sous-domaine (`horizon.exemple.fr`) sans aucun réglage. Pour un sous-chemin
(`exemple.fr/horizon`), indiquez-le avec `HORIZON_BASE_PATH=/horizon` et transmettez le chemin complet au conteneur.

Horizon lit `X-Forwarded-Proto` pour savoir que la connexion est en HTTPS et protège alors son cookie de session.
Les passkeys sont liées au nom de domaine par lequel vous ouvrez Horizon : une passkey créée sur
`horizon.exemple.fr` ne fonctionne que là.

Si une application est protégée par un proxy d'authentification (Authelia, authentik…), indiquez dans la tuile,
sous « Options avancées », une adresse interne par laquelle le serveur Horizon la joint directement (par exemple
`http://192.168.1.10:8989`). Les certificats auto-signés (Proxmox, Portainer, TrueNAS…) s'acceptent tuile par tuile : leur
empreinte est mémorisée au premier contact, et Horizon s'arrête si elle change.

## Clés des applications

Les clés d'API sont chiffrées dans la base avec une clé propre à votre installation, `secret.key`, créée dans le
dossier de données au premier lancement. Elles ne sont jamais renvoyées au navigateur. Sauvegardez `secret.key`
avec `horizon.sqlite` : sans lui, les clés des applications seront à saisir de nouveau.

TrueNAS exige une adresse en `https://` : Horizon refuse d'envoyer ses clés en `http://`, car TrueNAS révoque une
clé reçue sans chiffrement.

## Sauvegarde

Menu du compte › Sauvegarde (administrateurs).

- **Configuration** : « Exporter » télécharge un fichier YAML lisible (tableaux, sections, tuiles, icônes,
  apparence avec ses images), à garder, à modifier ou à reprendre sur un autre Horizon. « Importer un fichier… » montre ce qu'il
  contient, puis remplace les tableaux actuels ou les ajoute à côté. Les clés des applications et les comptes n'y
  figurent pas : après un import, les tuiles connectées à leur app attendent leur clé.
- **Copies de la base** : chaque jour, Horizon copie toute sa base dans `/data/backups` et garde les 7 dernières,
  plus une copie avant chaque mise à jour qui modifie la base. Elles se téléchargent depuis la même fenêtre.

Pour revenir à une copie : arrêtez le conteneur, remplacez `/data/horizon.sqlite` par la copie (renommée
`horizon.sqlite`), puis redémarrez. Le fichier `secret.key` doit rester celui de l'installation.

## Accès perdu

Si plus aucun administrateur ne peut se connecter (mot de passe oublié, téléphone perdu sans codes de secours) :

```bash
docker exec horizon horizon reset-admin
```

La commande réactive le compte administrateur, retire sa double authentification et ses passkeys, et affiche un
lien à ouvrir dans le navigateur pour choisir un nouveau mot de passe. Avec plusieurs administrateurs, précisez
lequel : `horizon reset-admin identifiant`.

## Réglages avancés

| Variable | Par défaut | Rôle |
|----------|------------|------|
| `HORIZON_PORT` | `7480` | Port d'écoute dans le conteneur |
| `HORIZON_BASE_PATH` | `/` | Sous-chemin, si le proxy sert Horizon sous un préfixe |
| `HORIZON_LOG` | `info` | Niveau de journal (`warn`, `info`, `debug`) |
| `HORIZON_DATA_DIR` | `/data` | Dossier de la base |

Le conteneur tourne avec l'utilisateur `99:100`. Avec un dossier de l'hôte plutôt qu'un volume nommé, donnez-lui
ces droits : `chown -R 99:100 /chemin/vers/horizon`.

## Développement

```bash
cd web && npm ci && npm run dev          # interface sur http://localhost:5173
HORIZON_DATA_DIR=./data cargo run        # serveur sur le port 7480, à lancer à la racine
```

Build complet : `docker build -t horizon:dev .`
