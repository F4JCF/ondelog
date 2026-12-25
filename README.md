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
- **Pays et drapeau** : le pays DXCC (339 entités), le continent et la zone CQ sont trouvés à partir de l'indicatif
  (y compris `EA/F4XXX`, `F4XXX/P`) et affichés avec le drapeau à la saisie et dans la liste. Ils sont enregistrés dans
  les champs ADIF `COUNTRY`, `DXCC`, `CONT`, `CQZ`.
- **Recherche d'indicatif** : nom, prénom, QTH et locator remplis automatiquement pendant la saisie depuis
  **QRZ.com**, **HamQTH.com** et **QRZCQ.com** (ordre réglable, le premier qui répond gagne).
- **CAT direct** (sans logiciel supplémentaire) : Icom CI-V (IC-705, IC-7300, IC-7610, IC-9700, IC-905, IC-7100…),
  Yaesu (FTDX101, FTDX10, FT-710, FT-991/A, FT-891, FT-817/818/857/897…), Kenwood (TS-890, TS-990, TS-590, TS-480, TS-2000),
  Elecraft (K3/K4, KX2/KX3), Xiegu. Fréquence, mode, émission/réception lus en continu. Hamlib `rigctld` reste disponible
  pour les autres postes.
- **Vu-mètres** S-mètre et ROS (SWR) lus par CAT, avec affichage animé.
- **Waterfall** de l'audio reçu (codec audio USB du poste ou carte son), graduations en fréquence réelle en USB.
- **Interface moderne** : thème bleu nuit, polices Inter et JetBrains Mono, panneau station (fréquence, vu-mètres, waterfall)
  masquable dans le menu *Affichage*.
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

## Contrôle du poste (CAT)

*Paramètres → Poste (CAT) → CAT direct* : choisir le modèle, le port (`COM3` sous Windows, `/dev/ttyUSB0` ou `/dev/ttyACM0`
sous Linux) et la vitesse. Réglez la même vitesse dans le menu du poste ; sur Icom, désactivez *CI-V USB Echo Back*.
Sous Linux, ajoutez votre utilisateur au groupe `dialout` une fois : `sudo usermod -aG dialout $USER` puis redémarrez la session.

Le waterfall se règle dans *Paramètres → Waterfall* : choisissez l'entrée « USB Audio CODEC » du poste.

### Hamlib (option)

Installer Hamlib (`sudo apt install libhamlib-utils` sous Mint, ou l'archive Windows de hamlib.github.io) et lancer par exemple
`rigctld -m 3073 -r /dev/ttyUSB0 -s 19200` (le numéro de modèle est donné par `rigctl -l`). Activer ensuite
*Paramètres → Contrôle du poste* (127.0.0.1:4532 par défaut).

## Opérations et programmes d'activation

Une opération regroupe les QSO d'une activation (POTA, WWFF, SOTA, GMA, WWBOTA, PARC, DFCF, DMF, DPLF, IOTA, ARLHS, WCA).
Menu Opération › Nouvelle opération : programme, référence(s), indicatif (/P), locator, puissance. Tant qu'elle est active,
chaque QSO enregistré reçoit les champs ADIF de l'activation ; le bandeau du haut montre le compteur de validation.
Opération › Choisir l'opération active passe d'une opération à l'autre.
Le champ « Réf. P2P » de la saisie note la référence de la station contactée.

Données hors ligne : les listes POTA, WWFF, SOTA, GMA, WWBOTA et PARC se téléchargent à la maison et servent sans réseau.
Pour les programmes sans liste publique, importez un CSV, ou en ligne de commande : `ondelog --import-refs DFCF chateaux.csv`.

## Concours (contest) et Cabrillo

Programme « Concours » dans la fiche d'opération : numéro de série automatique, échange fixe, alerte doublon,
catégories Cabrillo. En multi-opérateur, les PC du réseau partagent numéros et doublons par la synchro ; chaque PC
indique l'opérateur au micro. Opération › Exporter le concours (Cabrillo) crée le fichier Cabrillo 3.0.

## Spots et DX cluster

Trafic › Spots : activateurs POTA, WWFF, SOTA et WWBOTA en cours, et DX cluster telnet (nœud au choix, connexion avec
l'indicatif du profil, envoi de spots). Un clic sur un spot place le poste sur la fréquence et le mode, et prépare la saisie.

## CW au clavier et décodeur

Trafic › CW au clavier : émission par le keyer du poste (CAT) ou par la ligne DTR/RTS d'un port série, messages F1 à F5
({MYCALL} {CALL} {RST} {NAME} {OP} {NR}, prosignes <BT> <SK>…), CQ automatique. Le décodeur CW lit l'audio du poste
(entrée du waterfall) ; double-clic sur un indicatif décodé pour le placer dans la saisie.

## Messages vocaux

Trafic › Messages vocaux : six messages enregistrés au micro du PC (ou importés en WAV), réécoutés sur le PC, émis sur le poste
avec le PTT par le CAT, appel CQ automatique (émission, écoute, réémission). Boutons pour les mémoires vocales des Yaesu et Icom.

## Rotor d'antenne

Trafic › Rotor d'antenne : Yaesu GS-232 (et interfaces compatibles), Hy-Gain DCU-1 ou rotctld (Hamlib). Rose des vents
cliquable, azimut lu en continu, chemin court ou long vers le correspondant en un clic (aussi depuis la carte).

## Mémoires du poste et scan

Trafic › Mémoires du poste et scan : canaux sur le PC (double-clic pour rappeler), lecture et écriture des mémoires du poste
(Yaesu récents par MT, Icom par 1A 00) avec vérification, import/export CSV, scan des mémoires ou d'une plage avec arrêt sur signal.

## Modes numériques FT8 et FT4

Trafic › Modes numériques : décodage de chaque créneau (dB, DT, fréquence, pays, distance), réponse par double-clic, CQ,
séquence automatique comme WSJT-X, notation au carnet, émission par la carte son du poste avec PTT par le CAT. Décodeur et
codeur : ft8_lib (Kārlis Goba, MIT), compilée avec OndeLog. La séquence automatique n'émet jamais si l'émission n'a pas été
activée par l'opérateur.

## RTTY et PSK31

Trafic › RTTY et PSK31 : réception en continu (PSK31 avec AFC, RTTY 45 bauds 170 Hz, inversion), accord par clic sur une
petite chute d'eau, squelch, indicatifs repérés dans le texte, macros F1 à F5 modifiables, émission par la carte son du
poste avec PTT par le CAT, notation au carnet (RTTY ou PSK / PSK31). Modems repris de CAT Pilot.

## SSTV

Trafic › SSTV : réception des images (mode reconnu par l'en-tête VIS : Robot 36/72, Martin 1/2, Scottie 1/2/DX, PD 120/180),
redressées et enregistrées en PNG ; émission d'une image choisie ou de la dernière reçue, avec texte incrusté
({CALL} {MYCALL} {RST}…). Réception : slowrx (MIT) ; émission : sstv (MIT).

## Carte des QSO et ligne grise

Affichage › Carte des QSO et ligne grise : la nuit et les crépuscules en temps réel, les QSO du carnet (ou du filtre en cours) colorés par bande, les trajets orthodromiques depuis votre locator, le zoom à la molette. Un clic sur un QSO donne distance, azimut (et chemin long) et heures de lever et coucher du soleil des deux côtés.

## Lien avec WSJT-X

Paramètres › WSJT-X : OndeLog écoute les messages UDP de WSJT-X, JTDX, MSHV ou JS8Call (127.0.0.1:2237 par défaut, multidiffusion possible pour partager le port avec JTAlert ou GridTracker). Chaque QSO noté là-bas est ajouté au carnet avec le profil et l'opération en cours, sans doublon ; la barre d'état affiche la fréquence, le mode et le correspondant.

## Région IARU

Chaque profil de station porte sa région IARU (1, 2 ou 3), demandée à la première utilisation et proposée d'après l'indicatif
et le locator. Elle règle les bandes et leurs limites, le plan de bandes affiché, les fréquences de QSY et l'alerte « hors bande ».

## Cartes QSL personnalisées

Menu QSL › Créer des cartes QSL personnalisées. Les QSO viennent du carnet (sélection, sinon la vue filtrée) ou d'un fichier ADIF.
Le modèle (fond, photo, textes, logos, tableau des QSO) se règle à gauche ; les éléments se déplacent à la souris sur l'aperçu.
Dans les textes, les champs entre accolades sont remplacés : {MYCALL} {OPERATOR} {MYGRID} {MYCITY} {MYCOUNTRY} {MYCQ} {MYRIG}
{MYANT} {PWR} {MYSOTA} {MYPOTA} {CALL} {NAME} {QTH} {GRID} {COUNTRY} {DATE} {TIME} {BAND} {FREQ} {MODE} {RST} {COMMENT} {PSE_TNX}.
Export PDF A4 (3 cartes par page, filet de découpe) ou PNG 300 dpi.

## Installation

- **Windows** : télécharger `OndeLog.exe` (ou le .zip) et le lancer (aucune installation, aucune DLL requise).
  Windows SmartScreen peut avertir que l'éditeur est inconnu : *Informations complémentaires → Exécuter quand même*.
- **Linux Mint** (20 et suivants) : décompresser `OndeLog-linux-x64.tar.gz`, puis `./install.sh`.
  OndeLog apparaît dans le menu.

Les données sont dans `%APPDATA%\OndeLog\OndeLog\data` (Windows) ou `~/.local/share/ondelog` (Linux)
(menu *Fichier → Ouvrir le dossier des données*). **Mode portable** : créez un dossier `data` à côté de l'exécutable
(clé USB par exemple) ; OndeLog l'utilisera à la place.

## Mises à jour

Le menu **Mise à jour** vérifie au démarrage puis toutes les 6 heures s'il existe une nouvelle version sur GitHub ;
il passe en orange quand c'est le cas. *Mettre à jour maintenant* télécharge le nouveau fichier, vérifie son empreinte
SHA-256, remplace l'exécutable et relance OndeLog (QSO et réglages conservés).

Chaque modification poussée sur `main` est compilée par l'action GitHub (Windows et Linux) ; quand le numéro de version
de `Cargo.toml` change, une nouvelle *Release* `vX.Y.Z` est publiée avec les notes de `NOTES.md`.

## Compiler soi-même

```sh
# Rust : https://rustup.rs
cargo build --release                                  # binaire pour la machine courante (Windows ou Linux)
# Depuis Linux, pour Windows :
rustup target add x86_64-pc-windows-gnu && sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
cargo test                                             # tests (ADIF, synchro, CW, FT8, mémoires…)
# Un compilateur C est nécessaire pour ft8_lib (gcc, clang ou MSVC).
```

## Choix techniques

- **Rust + egui** : un seul exécutable natif (~9–13 Mo), démarrage instantané, très faible consommation (l'interface ne se
  redessine qu'en cas d'action ou une fois par seconde pour l'horloge) : adapté à un portable sur batterie.
- **SQLite** embarqué (mode WAL) : aucune installation de base de données.
- Synchronisation pair-à-pair sans serveur : aucun service à installer chez vous en dehors de Nextcloud.

## Licence

OndeLog est un logiciel libre sous licence **GNU GPL v3 ou ultérieure** (voir `LICENSE`).
Les licences des bibliothèques, polices, drapeaux et données utilisés sont dans `THIRD_PARTY_LICENSES.md`
(et dans le logiciel : *Aide › À propos et licences*). Après l'ajout ou la mise à jour d'une bibliothèque, ce fichier
se régénère avec `tools/licences.sh`.
