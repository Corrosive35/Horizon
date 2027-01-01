# Journal des versions

[English](CHANGELOG.en.md)

Les numéros de version suivent [SemVer](https://semver.org/lang/fr/). Chaque version publie l'image
`ghcr.io/corrosive35/horizon:<version>` ; `latest` suit la dernière.

## [0.2.0] - 2027-01-01

### Ajouts

- Connexion par Pocket ID, authentik, Keycloak ou un autre fournisseur OpenID Connect : association d'un compte existant,
  invitation, création de compte à la première connexion, groupes et administrateurs repris du fournisseur.
- Apparence : nom et logo à votre image, y compris sur la page de connexion, et image de fond avec un voile réglable.
- Interface en allemand, espagnol, italien, néerlandais et portugais.
- Températures en °F, au choix dans Mon compte ou d'après la région de l'appareil.
- Tuile RSS : les derniers articles de vos sites, jusqu'à huit flux par tuile.
- Listes sur les tuiles : qui regarde quoi, avec l'affiche (Plex, Jellyfin, Emby, Tautulli, à cocher) ; prochaines
  sorties (Sonarr, Radarr, Lidarr) ; téléchargements en cours (qBittorrent, Transmission).
- Unraid : proposition de tuiles à partir de vos conteneurs, sans accès au socket Docker ; journal d'un conteneur dans
  le panneau ; état de l'onduleur.
- Météo : cliquez dessus pour les prochains jours, la pluie, le soleil, la qualité de l'air et les pollens.
- Forgejo et Gitea : dernière exécution des Actions d'un dépôt suivi.
- Recherche : le web en dernier recours, avec le moteur choisi dans Mon compte.
- Horizon s'installe comme une application sur téléphone et ordinateur (HTTPS requis).
- Une clé facultative enregistrée peut être effacée depuis la fenêtre de la tuile.
- Catalogue : slskd, SaveSync-Server, Dockhand, Arcane, Komodo, FreshRSS, Miniflux, Karakeep, Komga, Kavita, ntfy,
  Healthchecks, Gatus, Backrest, Gluetun, Vikunja, RomM, changedetection.io, n8n, Ollama, Open WebUI, Pocket ID,
  QBDL.Web, C411, UNIT3D (compte sur un tracker), autobrr, qui, Tdarr et Maintainerr.
- Catalogue, avec des chiffres sur la tuile : Jellystat, PhotoPrism, Calibre-Web, Kapowarr, Wizarr, linkding,
  BookStack, Trilium, Tandoor, Grocy, Homebox, Homebridge, evcc, OctoPrint, Mainsail, Fluidd, Netdata, Prometheus,
  PeaNUT, Cup, Kopia, Technitium DNS, NetBird et Jenkins.
- Catalogue, avec lien et statut : 62 applications de plus, dont Stirling PDF, Authelia, Node-RED, Zigbee2MQTT, Jeedom,
  Dockge, Cockpit, Synology DSM, Seafile, Actual Budget, Firefly III, Memos, SearXNG et ComfyUI.
- Sites proposés : 70 de plus, utilisables partout, dont Apple Music, HBO Max, Steam, TikTok, Google Docs, Proton
  Drive, Microsoft Copilot, Todoist, OpenStreetMap, AWS, PayPal, Booking.com, Duolingo et Internet Archive.
- Fenêtre d'ajout : choix d'une catégorie, à côté de la recherche.
- Unraid : sur la tuile, durée de fonctionnement des conteneurs épinglés et température des disques épinglés.

### Changements

- La météo est propre à chaque utilisateur (Mon compte, ou « Ajouter la météo » en mode Modifier) ; les
  visiteurs n'en ont plus. Le lieu choisi jusqu'ici est repris pour chaque compte.
- Unraid et TrueNAS : plus de limite au nombre d'éléments épinglés sur une tuile.
- Amazon, Vinted et Wikipedia sont proposés à leur adresse internationale.

### Retraits

- Les raccourcis vers des sites propres à un pays ne sont plus proposés : impots.gouv.fr, ameli.fr, Doctolib, Leboncoin,
  Le Monde, france.tv, Canal+, et les messageries Orange, Free, SFR, laposte.net, GMX, Infomaniak, mailbox.org et
  Posteo. Vos tuiles existantes restent en place.

## [0.1.0] - 2026-12-19

Première version publiée.

### Installation

- Une image Docker (amd64 et arm64), un volume `/data`, un port (7480) ; gabarit Unraid fourni.
- Assistant de premier démarrage : création du compte administrateur, tout le reste se règle dans l'interface.
- Fonctionne derrière n'importe quel reverse proxy, en sous-domaine ou en sous-chemin (`HORIZON_BASE_PATH`).

### Tableau de bord

- Tableaux (onglets), sections et tuiles ; ajout depuis un catalogue d'une soixantaine d'applications
  auto-hébergées et de près de soixante-dix sites connus, ou par simple adresse (nom et icône récupérés).
- Placement libre : glisser-déposer à la souris, au doigt ou au clavier ; tuiles de 1 à 6 colonnes et rangées,
  mode icône seule (quatre par case) ; nombre de colonnes réglé par tableau, identique sur tous les écrans.
- Statut de chaque application (pastille verte, orange ou rouge), recherche (`/` ou Ctrl+K), apparence
  (fond, couleur, taille des tuiles, horloge, météo Open-Meteo, ressources du serveur), thème clair ou sombre,
  français et anglais.
- Fenêtres qui se ferment d'un clic à l'extérieur sans rien enregistrer ; confirmations dans l'interface.

### Données et actions des applications

- Chiffres utiles sur les tuiles, lus par le serveur en lecture seule, chacun à son rythme : téléchargements
  (Sonarr, Radarr, qBittorrent, SABnzbd…), médias (Jellyfin, Plex, Emby, Tautulli…), réseau (Pi-hole,
  AdGuard Home, Traefik, OPNsense…), serveurs (Unraid, TrueNAS, Proxmox, Glances, Scrutiny…), supervision
  (What's Up Docker, Beszel, Gotify, Uptime Kuma…), messagerie (mailcow, Mail-in-a-Box, Mailpit), GitHub.
- Actions, désactivées par défaut, réservées aux administrateurs et journalisées : pause de Pi-hole, conteneurs
  et VM d'Unraid et de TrueNAS (démarrer, arrêter, mettre à jour), vitesse réduite ou pause des clients de
  téléchargement, recherche des manquants, analyse des bibliothèques, test de débit.
- Clés d'API chiffrées avec une clé propre à l'installation, jamais renvoyées au navigateur ; certificats
  auto-signés acceptés tuile par tuile, avec empreinte mémorisée.

### Utilisateurs et partage

- Comptes invités par un lien à usage unique ; groupes ; visibilité par tableau, section ou tuile ; accès sans
  compte, limité à ce qui est marqué « Public ».
- Groupe « Administrateurs » tenu à jour automatiquement, visibilité par défaut des nouvelles tuiles ; groupe
  personnel pour chaque compte.
- Espace de chaque utilisateur : ses propres sections et liens, et sa propre disposition des tuiles partagées.

### Sécurité et sauvegarde

- Double authentification (application TOTP, codes de secours) et passkeys.
- Commande `horizon reset-admin` en cas d'accès perdu.
- Export et import de la configuration en YAML ; copie quotidienne de la base (7 gardées) et avant chaque mise à
  jour du schéma.

[0.2.0]: https://github.com/Corrosive35/Horizon/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/Corrosive35/Horizon/tree/v0.1.0
