# OndeLog

Carnet de trafic radioamateur léger pour **Windows** et **Linux Mint**, écrit en Rust (interface egui, base SQLite).
Pensé pour être utilisé sur un PC fixe **et** un portable : les carnets se synchronisent tout seuls dès que les deux PC
sont sur le même réseau, et une sauvegarde part sur **Nextcloud** quand vous êtes au domicile.

## Fonctions

- **Saisie rapide** : indicatif, date/heure UTC automatique, fréquence → bande automatique, mode, RST (valeurs par défaut selon le mode),
  nom, QTH, locator, puissance, commentaire. `Entrée` enregistre, `Échap` efface.
- **Contrôle des doublons** : en tapant l'indicatif, affichage des QSO précédents, alerte doublon bande/mode, reprise du nom/QTH/locator.
- **Profils de station** : station fixe, portable (`F4XXX/P`), mobile, opération depuis l'étranger (`EA/F4XXX`)…
  Chaque profil porte l'indicatif utilisé, l'opérateur, le locator, la ville, le pays/DXCC, les références SOTA/POTA, le poste,
  l'antenne et la puissance. Le profil actif est choisi en haut à droite et recopié dans chaque QSO (champs ADIF `STATION_CALLSIGN`,
  `OPERATOR`, `MY_GRIDSQUARE`, `MY_CITY`, `MY_COUNTRY`, `MY_DXCC`, `MY_SOTA_REF`, `MY_POTA_REF`…). Les profils sont synchronisés entre PC.
- **Gestion des QSL** : papier (envoyée/reçue + dates, bureau/direct, manager), LoTW, eQSL, Club Log.
  Filtres « QSL papier à envoyer », « envoyée non reçue », « LoTW / eQSL / Club Log non envoyés », marquage groupé
  (sélection ou vue filtrée) et export ADIF pour TQSL / eQSL / Club Log.
- **Import / export ADIF** (ADIF 3), avec détection des doublons à l'import. En ligne de commande : `ondelog --import carnet.adi`
  (pratique pour reprendre le carnet d'un autre logiciel).
- **Statistiques** par bande et par mode, QSL reçues.
- **Lecture du poste** via Hamlib `rigctld` (fréquence et mode remplis automatiquement).
- Tableau virtualisé : seules les lignes visibles sont dessinées, la liste reste fluide avec des dizaines de milliers de QSO.

## Synchronisation entre PC (réseau local)

1. Sur le premier PC : *Paramètres → Synchronisation → Générer* puis *Copier* la clé.
2. Sur le second PC : coller la même clé, *Enregistrer*.
3. C'est tout : les PC se trouvent automatiquement (diffusion UDP sur le port 47821) et échangent les QSO (TCP 47821).
   Chaque nouvelle saisie part immédiatement vers l'autre PC, puis une synchro complète a lieu toutes les 60 s.

Fonctionnement : chaque QSO a un identifiant unique et une date de dernière modification ; en cas de modification du même QSO
sur les deux PC, **la plus récente gagne**. Les suppressions sont propagées. Les PC s'authentifient mutuellement avec la clé
(HMAC-SHA256) : un PC sans la clé ne peut ni lire ni écrire dans votre carnet. Les données circulent en clair sur le réseau local.

> **Windows** : au premier lancement, autorisez OndeLog dans le pare-feu pour les **réseaux privés**, et vérifiez que votre
> réseau domestique est bien déclaré « privé ». **Linux Mint** : si le pare-feu (gufw) est actif, ouvrez le port 47821 en UDP et TCP
> (`sudo ufw allow 47821`).

## Sauvegarde Nextcloud

*Paramètres → Sauvegarde Nextcloud* : adresse du serveur, utilisateur, **mot de passe d'application** (Nextcloud →
Paramètres personnels → Sécurité → Appareils et sessions → Créer un mot de passe d'application), dossier distant.

Le domicile est détecté ainsi :
- si un ou plusieurs SSID Wi-Fi sont renseignés (bouton *Wi-Fi actuel*), le portable doit être connecté à l'un d'eux ;
- un PC en filaire (sans Wi-Fi) ou sans SSID renseigné est considéré au domicile dès que le serveur Nextcloud répond.

Dès l'arrivée au domicile, s'il y a du nouveau depuis la dernière sauvegarde, OndeLog envoie un export **ADIF** et une copie
complète de la base **SQLite** (`ondelog-<PC>-<date>.adi/.sqlite`), puis au plus toutes les 30 min tant que des QSO sont ajoutés.
Seules les N dernières sauvegardes de chaque PC sont gardées (30 par défaut). Menu *Réseau → Sauvegarder maintenant* pour forcer.

## Contrôle du poste (Hamlib)

Installer Hamlib (`sudo apt install libhamlib-utils` sous Mint, ou l'archive Windows de hamlib.github.io) et lancer par exemple
`rigctld -m 3073 -r /dev/ttyUSB0 -s 19200` (le numéro de modèle est donné par `rigctl -l`). Activer ensuite
*Paramètres → Contrôle du poste* (127.0.0.1:4532 par défaut).

## Installation

- **Windows** : décompresser `OndeLog-windows-x64.zip` et lancer `OndeLog.exe` (aucune installation, aucune DLL requise).
  Windows SmartScreen peut avertir que l'éditeur est inconnu : *Informations complémentaires → Exécuter quand même*.
- **Linux Mint** (20 et suivants) : décompresser `OndeLog-linux-x64.tar.gz`, puis `./install.sh`.
  OndeLog apparaît dans le menu.

Les données sont dans `%APPDATA%\OndeLog\OndeLog\data` (Windows) ou `~/.local/share/ondelog` (Linux)
(menu *Fichier → Ouvrir le dossier des données*). **Mode portable** : créez un dossier `data` à côté de l'exécutable
(clé USB par exemple) ; OndeLog l'utilisera à la place.

## Compiler soi-même

```sh
# Rust : https://rustup.rs
cargo build --release                                  # binaire pour la machine courante (Windows ou Linux)
# Depuis Linux, pour Windows :
rustup target add x86_64-pc-windows-gnu && sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
cargo test                                             # tests (ADIF, synchro, conflits)
```

## Choix techniques

- **Rust + egui** : un seul exécutable natif (~9–13 Mo), démarrage instantané, très faible consommation (l'interface ne se
  redessine qu'en cas d'action ou une fois par seconde pour l'horloge) : adapté à un portable sur batterie.
- **SQLite** embarqué (mode WAL) : aucune installation de base de données.
- Synchronisation pair-à-pair sans serveur : aucun service à installer chez vous en dehors de Nextcloud.

Licence : GPL-3.0-or-later.
