## OndeLog 0.73.0

**« Synchroniser maintenant » sauvegarde le carnet et met à jour tous les PC en même temps**

- *Réseau › Synchroniser maintenant* : chaque PC copie d'abord son carnet sur son disque (ADIF et base complète), puis tous les PC allumés sont mis à jour ensemble. Il suffit de le demander sur un seul PC : les QSO de chacun arrivent sur tous les autres.
- Les copies sont dans le dossier des données, `sauvegardes/avant-synchro` ; les 10 dernières sont gardées.
- Si Nextcloud est configuré, l'échange et la sauvegarde Nextcloud partent aussi, sur tous les PC.
- Un message en bas de la fenêtre donne le résultat : PC à jour, et PC en échec avec la raison.
- La synchronisation automatique contacte aussi tous les PC en même temps : un PC lent ou éteint ne retarde plus les autres.
- Corrigé : un QSO saisi à l'instant précis où une synchronisation arrivait pouvait ne pas partir vers les autres PC.
- Installez cette version sur tous les PC : une version plus ancienne se synchronise, mais ne fait pas la copie.
- Mode d'emploi mis à jour (chapitres 25 et 26).

## OndeLog 0.72.0

**Les derniers QSO partent aussi tout seuls vers HamQTH et QRZCQ**

- *Paramètres › QSL en ligne › Envoi automatique des QSO notés* : deux nouvelles cases, **HamQTH** et **QRZCQ**, à côté de QRZ Logbook, LoTW, eQSL, Club Log et HRDLog.net. Chaque QSO noté est envoyé, puis marqué envoyé ; sans Internet, il attend.
- **HamQTH** : le compte de la recherche du nom suffit. **QRZCQ** : il faut la clé API de votre compte ; les QSO partent groupés, une fois par minute au plus, comme le site le demande.
- Menu *QSL* : *Envoyer à HamQTH* et *Envoyer à QRZCQ*, pour les QSO déjà au carnet.
- Comme pour les autres services, F4XXX, F4XXX/P et FR/F4XXX/P restent séparés (rubrique *Autres indicatifs*).
- Mode d'emploi mis à jour (chapitre 22).

## OndeLog 0.71.0

- **Spots : coche verte sur les références déjà contactées** (POTA, WWFF, SOTA, WWBOTA), comme pour l'indicatif. La référence passe en gris avec ✓ dès qu'elle est dans le carnet comme référence contactée, quelles que soient la bande et la station.
- **Alertes DX : la sélection des bandes s'applique aussi à la liste** des alertes de la session et à la carte grand écran. Avec 40m seul, seules les alertes du 40 m restent affichées ; les autres reviennent avec « toutes ». Même chose pour les cases (nouvelle entité, bande, à confirmer, IOTA). Une bande ajoutée fait réexaminer les spots des 15 dernières minutes.
- **Changer le profil d'un QSO déjà enregistré** : ligne **Profil** dans *Modifier le QSO*, ou *Corriger en lot*, champ *Profil de station*, pour plusieurs QSO (avec aperçu et annulation). L'indicatif, le locator, le poste, l'antenne… suivent ; les références d'une activation sont gardées.
- Spots WWFF : l'heure UTC s'affiche correctement (un nombre du type « 1798… » apparaissait à sa place), et le tri du plus récent au plus ancien est rétabli.
- Mode d'emploi mis à jour (chapitres 7 et 12).

## OndeLog 0.70.0

**Chaque indicatif a ses propres comptes QSL**

- **F4XXX, F4XXX/P et FR/F4XXX/P sont maintenant séparés** pour LoTW, eQSL, QRZ Logbook, Club Log et HRDLog.net. Un QSO part par le compte de son indicatif exact, et jamais par celui d'un autre.
- *Paramètres › QSL en ligne* : les comptes déjà renseignés sont rattachés à votre indicatif principal (**à vérifier en haut de l'onglet**), et la nouvelle rubrique **Autres indicatifs** reçoit ceux du portable et de l'étranger.
- Sans compte à son indicatif, un QSO n'est ni envoyé ni marqué envoyé : un message et la file d'envoi le signalent.
- LoTW : l'envoi est refusé si le lieu de station TQSL est à un autre indicatif.
- Confirmations LoTW et eQSL rapprochées avec votre indicatif exact ; chaque compte eQSL est relevé.
- Cartes papier : le profil actif ne complète plus (ville, poste, antenne…) une carte faite sous un autre indicatif.
- Export pour LoTW / eQSL / Club Log : un fichier par indicatif.
- Mode d'emploi mis à jour (chapitre 22).

## OndeLog 0.69.0

- **Signature des versions, première étape** : l'auteur peut créer sa clé et signer une version (Mise à jour › Signer une version). La clé secrète reste sur son PC, protégée par un mot de passe.
- OndeLog sait vérifier la signature d'une nouvelle version. Elle sera exigée dès que la clé publique sera inscrite dans le logiciel ; rien ne change pour les mises à jour d'ici là.
- Mode d'emploi mis à jour (chapitre 2).

## OndeLog 0.68.0

- **Mots de passe chiffrés** : les mots de passe et les clés des réglages (QRZ.com, LoTW, eQSL, Club Log, Nextcloud, accès à distance, synchro…) sont chiffrés dans `settings.json`. La clé est gardée par la session Windows, ou par le trousseau de clés sous Linux. Ceux déjà enregistrés sont chiffrés au premier lancement, sans rien à faire.
- Mode portable (clé USB) : les mots de passe sont à saisir une fois sur chaque PC.
- Si le trousseau de Linux est absent ou verrouillé, OndeLog le signale en orange dans la barre d'état et continue de fonctionner.
- Retour à une version plus ancienne : les mots de passe seront à ressaisir.
- Mode d'emploi mis à jour (chapitre 31).

## OndeLog 0.67.0

- **Licences** : Aide › À propos et licences montre maintenant le texte complet de la licence d'OndeLog (GPL v3), celles des données, des polices et du décodeur FT8, et celles des bibliothèques, avec une recherche par nom. Un bouton les enregistre dans un fichier texte.
- Textes de licence manquants ajoutés : drapeaux (flag-icons), polices Inter et JetBrains Mono ; sources des données téléchargées (OpenStreetMap, SatNOGS, CelesTrak) citées.

## OndeLog 0.66.0

**Appli Android pour le terrain, synchronisée avec les PC**

- Nouvelle appli **OndeLog Android** (APK joint à la release « android-v0.1.1 », ou fourni à part) : saisie rapide en activation, locator GPS du téléphone, opération active avec compteur, spots POTA / SOTA / WWFF, carnet et export ADIF.
- Le téléphone se synchronise avec les PC sur le Wi-Fi de la maison, avec **la même clé de synchro** (rien à changer sur les PC).
- **Synchro par Nextcloud** : nouvelle case dans *Paramètres › Nextcloud* « Échanger aussi les QSO par Nextcloud avec le téléphone et les appareils hors du réseau local ». Les QSO, profils et opérations passent par le dossier `synchro` du serveur, signés avec la clé de synchro ; fonctionne même hors du domicile dès que le serveur répond.
- Mode d'emploi mis à jour (chapitre 25).

## OndeLog 0.65.1

Version de sécurité, conseillée à tous.

- Réception des QSO d'autres logiciels (port 2333) : les demandes venant d'un navigateur web sont refusées.
- LoTW, eQSL et autres services en ligne : les messages d'erreur ne montrent plus l'adresse demandée, qui pouvait contenir l'identifiant et le mot de passe.
- Accès à distance : le PTT est coupé après 3 secondes si la liaison se fige, même sans sortie audio vers le poste. Mettez à jour la station et le PC distant : avec un distant d'une version plus ancienne, la coupure se fait au bout de 2 minutes.
- Enregistrements audio et images de QSL : seuls les fichiers des dossiers d'OndeLog peuvent être ouverts ou effacés depuis un QSO.
- Import ADIF : un fichier mal formé ne ferme plus le logiciel.
- Synchro locale : les messages trop gros sont refusés tant que la clé n'est pas vérifiée.
- Mode d'emploi mis à jour (chapitre 5 et réception de VarAC).

## OndeLog 0.65.0

- **Trafic par QO-100** : nouvelle ligne Transmission dans la saisie (Directe ou QO-100), bouton QO-100 en mode terrain, mot « qo-100 » en saisie rapide. Le QSO est noté comme LoTW le demande (PROP_MODE = SAT, SAT_NAME = QO-100, 13cm / 3cm) avec les fréquences de montée et de descente.
- Fréquence tapée en montée (2400 MHz) ou en descente (10489 MHz), avec la partie du plan de bande AMSAT-DL ; réglage du transverter pour la reprendre du poste ; azimut et élévation de l'antenne.

## OndeLog 0.64.0

- Autonomie de la batterie extérieure du poste dans la vignette Station (ou Opération en cours) : charge en %, barre et temps restant estimé d'après la tension lue par le CAT, la capacité, le type de batterie (LiFePO4 ou plomb) et la consommation réelle (part d'émission des 30 dernières minutes). Réglages dans Paramètres › Général.

## OndeLog 0.63.1

- Exemples de locator des messages et du mode d'emploi remplacés par un locator fictif (JN18EU).

## OndeLog 0.63.0

- Les fenêtres d'outils (Mémoires et scan, Spots, modes numériques FT8 / RTTY / SSTV, CW, Satellites, APRS, WSPR, Statistiques, Diplômes, cartes QSL, correction en lot…) s'ouvrent à la taille de l'écran.
- Mode d'emploi : captures refaites avec le nouvel aspect, sur une station de démonstration (indicatif fictif F9DEMO) ; aucune donnée personnelle dans les images ni dans les exemples.

## OndeLog 0.62.1

- Recherche du nom : si aucun identifiant QRZ.com, HamQTH ou QRZCQ n'est renseigné sur ce PC (chaque PC a ses propres réglages), ou si la recherche est désactivée, la saisie le dit en orange au lieu de rester muette.
- Fenêtre : agrandie à l'écran du PC au démarrage, même quand le gestionnaire de fenêtres Linux ignore la demande, et jamais plus grande que l'écran ; sur un petit écran (portable 1366×768), le panneau des galvanomètres est moins haut pour laisser plus de place au carnet.
- Mode d'emploi mis à jour (chapitre 28).

## OndeLog 0.62.0

- Carnet : un clic sur le titre d'une colonne (Bande, Mode, Fréq., Nom, Locator, Station, Commentaire, reports, indicatif, date) ouvre la correction en lot de ce champ pour les QSO sélectionnés, ou pour tous les QSO affichés : toute la colonne change d'un coup, avec aperçu et annulation.
- Panneau « Poste · fréquence et mesures » plus étroit, panneau « Audio / DSP » plus large.
- Mode d'emploi mis à jour (chapitre 7).

## OndeLog 0.61.1

- Galvanomètres S-mètre, ROS et puissance : les grands libellés « S », « ROS » et « PO » au centre des cadrans sont retirés ; le nom reste sous chaque cadran.

## OndeLog 0.61.0

**QSL reçues visibles dans « Modifier le QSO »**

- Ligne « QSL reçues » : LoTW, eQSL et papier en vert, avec la date de réception.
- Image de la carte eQSL reçue, téléchargée toute seule chez eQSL à l'ouverture du QSO.
- Scan ou photo de la carte papier à joindre (le QSO est marqué QSL papier reçue).
- Clic sur une carte : affichage en grand.
- Mode d'emploi mis à jour (chapitre 22).

## OndeLog 0.60.0

- Bandeau du haut : la vignette GNSS / GPS est retirée ; les autres vignettes se partagent la place (le GPS reste dans Station › GPS et références proches).
- Menus Fichier, Station, Opération, QSL, Réseau, Trafic, Affichage et Paramètres : commandes classées par ordre alphabétique (Quitter reste en bas du menu Fichier).
- Mode d'emploi mis à jour (chapitre 4).

## OndeLog 0.59.0

**HRDLog.net**

- Paramètres › QSL en ligne : indicatif et code d'envoi (Upload code) HRDLog.net.
- QSL › Envoyer à HRDLog.net, et envoi automatique de chaque QSO noté comme pour QRZ Logbook, LoTW, eQSL et Club Log (attente sans Internet).
- Case « Afficher On Air » : la fréquence et le mode du poste apparaissent sur votre page HRDLog.net.
- Club Log et HRDLog.net ne proposent pas de recherche nom / QTH / locator : une note le rappelle dans Paramètres › Recherche (Club Log était déjà dans QSL en ligne).
- Mode d'emploi mis à jour (chapitres 22 et 28).

## OndeLog 0.58.0

**Saisie rapide d'un QSO sur une seule ligne**

- Tapez tout le QSO dans la case Indicatif puis Entrée, par exemple « F4ABC 57 55 #012 Jean ».
- Reconnus dans n'importe quel ordre : reports (envoyé puis reçu), #numéro reçu en concours, locator, fréquence (14.074 ou 7032k), bande, mode, puissance (5w), heure UTC (1432z), référence POTA / WWFF / SOTA / IOTA ; le premier mot restant est le prénom, la suite va dans le commentaire.
- La ligne « Entrée notera : … » montre ce qui a été compris avant d'enregistrer. Marche aussi en mode terrain.
- Mode d'emploi mis à jour (chapitre 6).

## OndeLog 0.57.0

**Spots dans l'ordre d'arrivée et bandeau du haut régulier**

- Trafic › Spots : dans tous les onglets (POTA, WWFF, SOTA, WWBOTA, DX cluster), le spot le plus récent est en haut, les plus anciens en bas, y compris au passage de minuit UTC.
- Bandeau du haut : les vignettes Opération, VFO A/B, GPS, Poste et Horloge ont toutes la même largeur et la même hauteur, calculées selon la largeur de l'écran ; un texte trop long est coupé au lieu d'agrandir la vignette.
- Mode d'emploi mis à jour (chapitres 4 et 12).

## OndeLog 0.56.0

**Export au format de chaque programme** (Opération › Exporter pour POTA / WWFF / SOTA)

- POTA : un fichier ADIF par parc et par jour UTC, nommé CALL@PARC-AAAAMMJJ.adi, avec MY_SIG / MY_SIG_INFO / MY_POTA_REF ; n-fer : un fichier par parc ; passage de minuit UTC : un fichier par jour.
- WWFF : un fichier ADIF par référence (CALL@REF AAAAMMJJ.adi) avec MY_WWFF_REF.
- SOTA : CSV V2 de la base SOTA (bande, mode, sommet du correspondant en sommet à sommet).
- Les fichiers sont écrits dans le dossier choisi, qui s'ouvre ensuite ; le message rappelle où les envoyer.
- Mode d'emploi mis à jour (chapitre 9).

## OndeLog 0.55.0

**Coupures du CAT en émission** (la HF revient sur le câble USB, souvent sur 40 m)

- OndeLog se reconnecte tout seul dès que le port du poste revient, et le dit : « Poste : reconnexion… » puis « Poste reconnecté ».
- Chaque coupure est notée : la barre d'état affiche en orange « ⚠ N coupure(s) CAT » pendant 30 min, avec les heures au survol (en émission ou non).
- À la première coupure en émission, un message donne les remèdes : ferrites sur le câble USB, terre commune, self de choc sur le coaxial.
- Lecture du poste plus sûre : une coupure n'est comptée que si la liaison marchait.
- Mode d'emploi mis à jour (chapitre 32, Dépannage).

## OndeLog 0.54.0

**Aspect au plus près de la maquette** (retouches demandées)

- Couleurs ardoise de la maquette, panneaux à bande de titre : « Poste · fréquence et mesures », « Audio / DSP », « Opération / Nouveau QSO », « Carnet de trafic des QSO ».
- Grands galvanomètres à cadran ivoire, aiguille noire, zone rouge et moyeu sombre ; fréquence en grands chiffres ambre encadrée du mode et de RX/TX ; mini waterfall dessous ; afficheurs Tension (VD) et Courant (ID) en ambre.
- Bandeau VFO A / VFO B (VFO B lu sur Yaesu, Kenwood, Elecraft et Icom récents), horloge UTC ambre avec la date.
- Saisie dans un cadre « Indicatif / saisie du QSO », bouton ENREGISTRER ambre ; carnet avec en-têtes en capitales, indicatifs en orange.
- La colonne latérale « Opérations » est retirée (l'opération se choisit dans le menu Opération).
- La fenêtre s'ouvre à la taille de l'écran, et la mise en page suit la largeur et la hauteur (essayée en 1280 × 760 et 1366 × 768).
- Mode d'emploi mis à jour (chapitre 4).

## OndeLog 0.53.0

**Hors ligne complet et file d'envoi visible** (Réseau › 📤 File d'envoi)

- OndeLog vérifie la connexion toutes les 20 s. Sans réseau, tout le reste marche normalement.
- Hors ligne, les QSO à envoyer automatiquement (QRZ Logbook, LoTW, eQSL, Club Log) et les spots de l'auto-spot attendent ; ils repartent seuls dès le retour du réseau, sans le délai de 10 min après une erreur.
- Spots : seul le plus récent de chaque activation est gardé, et un spot de plus de 30 min est abandonné.
- Barre d'état « Hors ligne · N en attente » (📶 ✗ en mode terrain) ; la fenêtre détaille chaque service, les erreurs, le prochain essai et les spots en attente. Bouton « Réessayer maintenant », case « Surveiller la connexion ».
- Mode d'emploi mis à jour (chapitre 9).

## OndeLog 0.52.0

**Nouvel aspect « façade de poste »** (d'après la maquette envoyée)

- Couleurs graphite (gris anthracite, afficheurs ambre). L'ancien aspect reste disponible : Affichage › Aspect › Bleu nuit.
- Bandeau du haut : opération en cours (ou station), poste et état du CAT, GPS (clic : fenêtre GPS), horloge UTC avec heure locale, locator et propagation.
- Vignette Fréquence : grands chiffres, pastilles bande / mode / RX-TX et le bandeau du plan de bandes (segments en couleur, repère de la fréquence, nature du segment) ; petit waterfall dessous quand la vignette audio est affichée.
- Trois galvanomètres à aiguille : S-mètre, ROS et puissance de sortie.
- Afficheurs Tension (alimentation du poste) et Courant (en émission). Puissance et courant sont lus sur les galvanomètres PO et ID du poste (Icom, Yaesu récents, Hamlib) : valeurs approchées.
- Vignette Audio / DSP (ou waterfall) à droite, comme avant.
- Mode d'emploi mis à jour (chapitre 4).

## OndeLog 0.51.0

**Sauvegarde automatique sur clé USB** (Fichier › 💾 Sauvegarde sur clé USB…)

- À chaque QSO noté, modifié ou effacé, tout le carnet est recopié sur la clé : `ondelog-carnet.adi` (ADIF complet), `ondelog-base.sqlite` (copie de la base) et une copie par jour dans `par-jour` (30 jours gardés, réglable).
- Écriture sûre : fichier provisoire puis renommage, jamais de carnet à moitié écrit si la clé est arrachée.
- Lecteurs détectés (E:, F:… sous Windows, /media/… sous Linux), bouton « Sauvegarder maintenant ».
- Barre d'état « Clé USB ✓ HH:MM », ou en orange « Clé USB absente : pas de sauvegarde » ; reprise automatique quand la clé revient. En mode terrain : 💾 ✓ / 💾 ✗ à côté du locator.
- Mode d'emploi mis à jour (chapitre 26).

## OndeLog 0.50.2

- « Poste muet » : le message conseille de débrancher et rebrancher l'USB du poste quand il dure (pilote USB bloqué : le poste s'allume et s'éteint encore mais ne répond plus). Mode d'emploi, chapitre 32.

## OndeLog 0.50.1

- **Carte grand écran** : un double-clic sur un spot de la carte ou sur une ligne des Alertes DX cale le poste sur la fréquence et le mode de la station, et met son indicatif dans la saisie. Le survol d'un spot donne indicatif, fréquence et mode.
- Mode d'emploi mis à jour (chapitre 20).

## OndeLog 0.50.0

**Réception WSPR** (Trafic › WSPR, onglet Réception)

- Écoute de la bande WSPR (poste réglé en USB données) et décodage de chaque créneau de 2 minutes ; liste des stations entendues avec report, DT, fréquence, puissance et distance.
- La balise écoute aussi entre ses émissions ; « WSPR : écoute » dans la barre d'état.
- Option **Envoyer mes réceptions à WSPRnet** (comme WSJT-X) : vous apparaissez sur les cartes WSPRnet et dans « Stations entendues ».
- Décodeur de la bibliothèque yodel (MIT ou Apache-2.0), sensible jusque vers −22 dB.
- Mode d'emploi mis à jour (chapitre 17).

## OndeLog 0.49.0

**APRS** (Trafic › APRS)

- **Par Internet (APRS-IS)** : connexion avec votre indicatif (mot de passe calculé tout seul), stations à moins de N km de vous, reconnexion automatique.
- **Par la radio** : modem AFSK 1 200 bauds intégré (pas de TNC à acheter) ; écoute par l'entrée audio du waterfall, émission par la sortie des modes numériques avec PTT par CAT, poste réglé sur 144,800 MHz en FM données, chemin WIDE1-1,WIDE2-1 réglable, délai d'émission réglable. Décode aussi les positions Mic-E, les objets et les stations météo.
- **Position** : GPS, position saisie ou centre du locator ; balise automatique (30 minutes par défaut) ou envoi à la demande ; SSID, symbole et commentaire au choix.
- **Carte** OpenStreetMap (zoom, déplacement, traces des mobiles) et **liste des stations** avec distance et azimut ; l'indicatif d'une station peut aller dans la saisie du QSO.
- **Messages** : conversations, accusés de réception, répétition jusqu'à l'accusé, notification et compteur dans la barre d'état.
- Journal des trames reçues et envoyées.
- Couche AX.25 et APRS : bibliothèque yodel (licence MIT ou Apache-2.0).
- Mode d'emploi mis à jour (chapitre 18).

## OndeLog 0.48.0

**WSPR** (Trafic › WSPR)

- **Balise** : émission WSPR de votre indicatif, locator et puissance, sur la bande choisie (le poste passe sur la fréquence WSPR en USB données), dans 20 % des créneaux de 2 minutes (réglable), par la sortie audio des modes numériques. Fonctionne fenêtre fermée, état dans la barre d'état, journal des émissions. Codage vérifié contre les vecteurs de référence de WSJT-X.
- **Carte des reports** : qui a entendu votre balise ces dernières heures (reports WSPRnet lus sur wspr.live), points colorés selon le report, trajets par bande, résumé (stations, pays, plus loin), liste, filtre par bande, mise à jour toutes les 5 minutes.
- La réception WSPR (décodage) suivra dans une prochaine version.
- Correction : le passage en mode données depuis le mode C4FM choisissait DATA-FM au lieu de DATA-USB.
- Mode d'emploi mis à jour (chapitre 17).

## OndeLog 0.47.0

**Enregistrement audio automatique de chaque QSO** (Trafic › Enregistrement audio des QSO)

- L'audio reçu du poste (la même entrée que le waterfall) est enregistré dès qu'un indicatif est tapé, avec les secondes qui précèdent (réglable), jusqu'à ce que le QSO soit noté ; repère rouge REC et durée en haut du formulaire.
- Le fichier WAV est rattaché à la ligne du QSO : haut-parleur 🔊 dans la liste pour l'écouter, boutons Écouter / Ouvrir / Effacer en modifiant le QSO. Rien n'est gardé si la saisie est effacée sans noter.
- En option, les QSO venus de FT8, WSJT-X ou VarAC gardent les dernières secondes d'audio.
- Effacement automatique après N jours (0 = jamais), place occupée affichée, dossier rangé par mois.
- Mode d'emploi mis à jour (chapitre 6).

## OndeLog 0.46.0

**Carnet du matériel** (Station › Carnet du matériel)

- Inventaire des postes, antennes, amplificateurs, boîtes d'accord et autres appareils : modèle, numéro de série, notes, bandes couvertes, réglage par bande (boîte d'accord, longueur des brins…) et **journal** daté (achat, réglage, réparation, mesure de ROS). Synchronisé entre les PC.
- **Matériel en service sur ce PC** : poste, amplificateur, boîte d'accord, antennes branchées par ordre de préférence, réglages. Chaque nouveau QSO reçoit le poste (MY_RIG), l'antenne qui couvre sa bande (MY_ANTENNA), l'amplificateur et les réglages, y compris les QSO venus de FT8, WSJT-X ou VarAC.
- Ligne **Matériel** dans le formulaire de saisie : antenne retenue, choix d'une antenne imposée (commutateur), accès au carnet.
- **Comparer** les antennes ou les postes, par bande : QSO, pays, distance médiane, meilleur DX, report FT8 moyen reçu, période.
- Mode d'emploi mis à jour (chapitre 8).

## OndeLog 0.45.0

**Prévision de propagation vers un pays** (Affichage › Prévision de propagation vers un pays)

- Tapez un pays (en français ou en anglais : « Japon », « USA »), un préfixe, un indicatif ou un locator : une grille montre, heure par heure et bande par bande (160 à 6 m), les chances d'ouverture vers ce pays.
- Choix du jour (jusqu'à six mois), du mode (phonie, CW, FT8) et du flux solaire (celui du jour par défaut, modifiable) ; l'indice K du jour est pris en compte.
- Distance, azimut (et chemin long), nombre de bonds, MUF et LUF au survol, meilleurs créneaux par bande.
- Les QSO déjà faits avec ce pays apparaissent dans la grille, à leur heure et sur leur bande.
- Calcul fait dans OndeLog (estimation simplifiée, pas VOACAP). Mode d'emploi mis à jour (chapitre 20).

## OndeLog 0.44.0

**Envoi automatique de chaque QSO noté** (Paramètres › QSL en ligne, en bas)

- Cases « Envoyer automatiquement à » **QRZ Logbook**, **LoTW**, **eQSL** et **Club Log** : chaque QSO noté part tout seul environ 20 secondes après avoir été noté, puis est marqué envoyé (avec la date du jour).
- Seuls les QSO notés après la mise en route sont envoyés ; pour l'ancien carnet, le menu QSL reste là.
- Sans Internet, les QSO attendent et partent dès que possible ; en cas d'erreur, un seul message et un nouvel essai 10 minutes plus tard.
- Avec plusieurs PC synchronisés, c'est le PC qui a noté le QSO qui l'envoie.

**QRZ Logbook**

- Nouveau service : clé API du carnet dans Paramètres › QSL en ligne, bouton **Tester la clé**, et menu QSL › Envoyer à QRZ Logbook. Un QSO déjà présent chez QRZ est simplement marqué envoyé (champ ADIF QRZCOM_QSO_UPLOAD_STATUS).
- Mode d'emploi mis à jour (chapitre 22).

## OndeLog 0.43.0

**Rechercher et corriger en lot** (Fichier › Rechercher et corriger en lot, ou « Corriger en lot… » au-dessus du tableau)

- Trouver des QSO d'après plusieurs critères (indicatif, bande, mode, dates, locator ou sans locator, mon indicatif, commentaire), ou partir de la sélection du tableau.
- Changer un champ sur tous à la fois : bande, mode, fréquence (la bande suit), locators, indicatifs, puissance, RST, nom, QTH, commentaire ou tout autre champ ADIF ; remplacer la valeur, un morceau de texte, ou vider le champ ; décaler l'heure de N minutes.
- Aperçu avant / après, confirmation, synchronisation sur les autres PC, et **Annuler la dernière correction**.

**Mode C4FM (System Fusion)**

- Nouveau mode C4FM dans la saisie et dans la pastille de mode : le FT-991 / FT-991A passe en C4FM par le CAT (les autres postes en FM), et le mode du poste en C4FM est repris dans la saisie.
- Export et import ADIF en MODE=DIGITALVOICE, SUBMODE=C4FM ; compté en phonie pour les diplômes et les concours.
- Mode d'emploi mis à jour (chapitres 5 et 7).

## OndeLog 0.42.0

**Import ADIF : contrôle des doublons avec confirmation**

- À chaque import d'un fichier ADIF (Fichier › Importer un fichier ADIF, ou fichier .adi glissé sur la fenêtre), OndeLog repère les **doublons possibles** : même indicatif, même bande et même mode qu'un QSO du carnet à 10 minutes près, même identifiant OndeLog, ou QSO présent deux fois dans le fichier.
- S'il y en a, une fenêtre les montre à côté du QSO déjà présent : pour chacun, **Doublon** (non importé) ou **À ajouter** (importé). Boutons « Tous des doublons », « Tous à ajouter », « Importer » et « Annuler l'import ».
- Sans doublon possible, l'import se fait directement comme avant.
- Mode d'emploi mis à jour (chapitre 30).

## OndeLog 0.41.1

- Le menu **Paramètres** regroupe maintenant **Paramètres du logiciel…**, **Réglages du poste…** et **Mémoires du poste et scan…** (ces deux derniers quittent le menu Trafic).
- Mode d'emploi mis à jour.

## OndeLog 0.41.0

**Régler le poste depuis OndeLog** (Trafic › Réglages du poste)

- **Onglet Façade** : volume, gain HF, squelch, préampli, atténuateur, AGC, noise blanker, DNR, notch automatique et manuel, contour, APF, largeur et décalage du filtre, filtre étroit, vitesse et tonalité CW, manipulateur, break-in, coupleur d'antenne (et lancement de l'accord), verrouillage, RIT / XIT, VFO A → B, échange des VFO. Yaesu récents et Icom en CAT natif, quelques réglages par rigctld.
- **Onglet Audio** : réglages de réception et d'émission sur une même page.
- **Onglet Menus du poste (FT-991 / FT-991A)** : les 153 menus EX001 à EX153, avec leur rôle en français, modifiables par listes et nombres ; chaque changement est relu pour vérification. Copie automatique des menus à chaque lecture, enregistrement et restauration d'un fichier de menus. Les menus de vitesse, délai et RTS du CAT restent à changer sur le poste.
- **Onglet Mémoires** : ouvre l'éditeur de mémoires (lecture, modification, écriture dans le poste) et ajoute VFO → mémoire en cours et Mémoire → VFO.
- **Vignette Réglages audio à la place du waterfall** : bouton 🔊 sur le waterfall ou Affichage › Réglages audio du poste à la place du waterfall. Boutons NB, DNR, DNF, NAR, PROC, MONI, VOX et curseurs volume, gain HF, DNR, micro, puissance, processeur.
- Mode d'emploi mis à jour (chapitre 5, et chapitre 16 pour les mémoires).

## OndeLog 0.40.1

**FT8 / FT4**

- Nouveau bouton **Accord** à côté du Niveau : il émet une tonalité continue (10 s au plus) à la fréquence TX ; le curseur **Niveau** agit en direct pendant ce temps, pour régler la puissance et l'ALC.
- Le Niveau s'affiche en pourcentage et ne descend plus jusqu'à zéro. En dessous de 5 %, un avertissement rouge signale que rien ne part.
- Mode d'emploi mis à jour (chapitre 17).

## OndeLog 0.40.0

**FT8 / FT4**

- **Vos appels n'étaient pas décodés quand l'horloge du PC était décalée.** Toutes les stations reçues affichaient un DT d'environ +1,6 s : l'horloge du PC était en avance, donc vos émissions partaient trop tôt. Nouvelle case **Recaler l'horloge** (cochée d'origine) : OndeLog corrige son heure d'après le DT des stations reçues, pour la réception et l'émission, et affiche la correction. Au-delà d'une seconde, un avertissement invite à synchroniser l'heure de Windows.
- La sortie audio est ouverte avant l'instant d'émission : le son part à l'heure même si Windows met du temps à ouvrir la carte son.
- **Une fois le contact établi, la suite du QSO se fait toute seule**, émission comprise (y compris le RR73 renvoyé si le correspondant répète son R-report). Une station inconnue qui vous appelle alors que l'émission est coupée n'a toujours sa réponse que préparée.
- **Quand le QSO est terminé et noté, ses lignes passent en gris** dans le tableau.
- Les indicatifs hors norme transmis en abrégé (<PI26FROST>) sont reconnus pendant la séquence.
- Mode d'emploi mis à jour (chapitre 17).

## OndeLog 0.39.0

**Modes numériques repris de CAT Pilot**

- **Une seule fenêtre à onglets** : FT8 / FT4, RTTY / PSK31 et SSTV, comme le panneau « Numérique » de CAT Pilot. Les entrées du menu Trafic ouvrent l'onglet voulu ; la sortie audio et le niveau sont communs.
- **Chute d'eau dans l'onglet FT8 / FT4**, avec les repères **RX** (vert) et **TX** (rouge) : clic = fréquence écoutée, Maj+clic ou clic droit = fréquence d'émission. En répondant à une station, le repère RX se place sur elle.
- Un **CQ d'un pays jamais contacté** ressort en orange dans le tableau.
- Avant chaque émission (FT8, RTTY, PSK31, SSTV), le poste passe tout seul en **mode données** (USB-D, ou FM-D en FM).
- À la première ouverture, la sortie audio **« USB Audio CODEC »** du poste est choisie d'office.
- La chute d'eau RTTY / PSK31 occupe toute la largeur de la fenêtre.
- Mode d'emploi mis à jour (chapitre 17).

## OndeLog 0.38.1

**Diplômes**

- Le logo du diplôme est maintenant en bas à droite, juste au-dessus de la signature (aperçu, PDF et PNG).
- Mode d'emploi mis à jour (chapitre 24).

## OndeLog 0.38.0

**Nouveau : les QSO de VarAC arrivent tout seuls dans le carnet**

- OndeLog écoute sur le port **2333** (UDP et TCP) les QSO envoyés par **VarAC** et d'autres logiciels : ADIF (choix « Log4OM » de VarAC), N1MM, DXKeeper et WSJT-X (choix « HRD »). Réglage dans *Paramètres › WSJT-X, VarAC*, activé d'origine.
- Dans VarAC : *Settings › Logging*, « Send log to (primary) » = **Log4OM**, IP **127.0.0.1**, port **2333**, Submode **VARA HF**.
- Si VarAC ne commande pas le poste, OndeLog complète la fréquence et la bande avec celles qu'il lit par le CAT.
- Les QSO reçus prennent le profil de station et l'opération en cours, sans doublon.
- Mode d'emploi : réglages pas à pas de VarAC, de VARA (PTT par le port « Standard » du FT-991A, menu 071 sur RTS) et d'OndeLog au chapitre 21.

## OndeLog 0.37.0

**Nouveau : liaisons VARA** (menu Trafic › VARA)

- OndeLog pilote le modem **VARA** d'EA5HVK (VARA HF, FM ou SAT, programme à installer à part) par le réseau : appel d'une station, CQ, réponse automatique quand on vous appelle, texte échangé à l'écran, macros F1 à F5.
- Le **PTT** passe par le CAT d'OndeLog (dans VARA, laissez le PTT sur « None » ou « VOX ») ; il est relâché par sécurité après 60 s ou si VARA se ferme.
- Chaque liaison est **notée au carnet** à sa fin : mode VARA HF (en ADIF : mode DYNAMIC, sous-mode VARA HF), fréquence du poste, S/B reçu, nom et locator trouvés par la recherche.
- Les modes VARA HF, VARA FM 1200, VARA FM 9600 et VARA SATELLITE sont aussi dans la liste des modes de la saisie.
- Mode d'emploi mis à jour (chapitre 18).

## OndeLog 0.36.5

**Corrections**

- **OndeLog se fermait d'un coup en cliquant sur une station en FT8** (merci pour le rapport de plantage !). La vraie cause : les alertes DX cherchent une référence IOTA dans les commentaires des spots, et un commentaire contenant une lettre accentuée (par exemple « Ê ») faisait planter cette recherche. Elle lit maintenant le texte lettre par lettre, accents compris.
- Même protection ajoutée partout où OndeLog découpe du texte venu de l'extérieur : lignes du DX cluster, recherche du pays DXCC, références IOTA, locators, réponses du poste (Yaesu, Kenwood, Elecraft), trames GPS et dates du bilan.
- Mode d'emploi mis à jour (chapitre 32).

## OndeLog 0.36.4

**Corrections**

- **OndeLog pouvait se fermer d'un coup en choisissant une station (FT8 ou saisie)** quand le carnet contenait un ancien QSO avec cet indicatif dont la date était incomplète (sans l'heure, par exemple après un import). Les dates sont maintenant lues sans risque partout : liste « Déjà contacté », carnet, carte, bilan, import ADIF.
- Si OndeLog se ferme quand même, la cause est gardée : au démarrage suivant, une fenêtre la montre avec un bouton **Copier le rapport** (fichier plantage-precedent.txt dans le dossier des données).
- Mode d'emploi mis à jour (chapitre 32).

## OndeLog 0.36.3

**Corrections**

- **CW par le keyer du poste sur Yaesu FT-991A, FT-891, FTdx… : le poste n'émettait pas.** Le texte était bien écrit dans la mémoire 5 du keyer, mais OndeLog demandait sa lecture avec la mauvaise commande (KY5 au lieu de KYA, comme le fait Hamlib). Même correction pour les boutons Mém. 1 à 5 (KY6 à KYA). Le FT-710 garde KY1 à KY5.
- Avant chaque envoi CW (texte, F1-F5, mémoires, essai de la ligne), OndeLog passe le poste en mode CW s'il n'y est pas et allume le BK-IN par le CAT (Yaesu, Icom, rigctld).
- Mode d'emploi mis à jour (chapitre 13).

## OndeLog 0.36.2

**Corrections**

- CW au clavier par ligne DTR ou RTS : bouton **Essai : clé baissée 2 s** pour vérifier que le poste passe en émission, et conseils adaptés au poste. Sur les Yaesu (FT-991A…), avertissement si le port choisi est celui du CAT : la manipulation passe par l'autre port USB (« Standard »), menu 062 PC KEYING, mode CW et BK-IN allumé.
- Le port du CAT est reconnu quelle que soit l'écriture (COM13 / com13).
- Mode d'emploi mis à jour (chapitre 13).

## OndeLog 0.36.0

**Nouveautés**

- **Bilan annuel** (Station › Bilan annuel) : les chiffres de l'année (QSO, indicatifs, pays, nouveaux pays, activations, références chassées, ODX, meilleure journée, QSL reçues, mois, bandes, modes), par indicatif ou pour tout le carnet.
- **PDF A4 de deux pages** : chiffres clés, histogramme mensuel, bandes et modes, records, carte du monde des contacts, pays et stations les plus contactés, nouveaux pays, activations. Aperçu dans la fenêtre.
- Mode d'emploi mis à jour (chapitre 24).

## OndeLog 0.35.0

**Nouveautés**

- **Carte grand écran** (Affichage › Carte grand écran) : fenêtre séparée pour un second écran, plein écran avec F11. Heure UTC en gros, QSO du jour (ou de l'activation, ou des 30 jours) avec trajets et indicatifs, spots en direct, alertes DX entourées, 12 derniers QSO à droite. Le dernier QSO est mis en valeur pendant une minute.
- Mode d'emploi mis à jour (chapitre 20).

## OndeLog 0.34.0

**Nouveautés**

- **Alertes DX** (Trafic › Alertes DX) : une fenêtre s'ouvre quand un spot annonce une **entité DXCC jamais contactée**, une entité **nouvelle sur la bande**, une **île IOTA** qui manque, ou (au choix) une entité jamais confirmée. Bouton « Accorder » pour aller sur le spot.
- Bandes surveillées au choix, connexion automatique au DX cluster au démarrage, historique des alertes de la séance.
- Liste des spots : badges NOUVEAU, BANDE, IOTA à côté de l'indicatif.
- Mode d'emploi mis à jour (chapitre 12).

## OndeLog 0.33.0

**Nouveautés**

- **Suivi des diplômes** (Station › Suivi des diplômes) : DXCC, WAS, IOTA, DDFM et départements (avec l'outre-mer), bande par bande. Contacté, confirmé (QSL papier, LoTW, eQSL au choix) ou manquant ; filtre par mode (CW, phonie, numérique) ; « Manquants » et « Contactés non confirmés » sur toutes les bandes ou une seule ; export CSV.
- Saisie : nouveaux champs **État / dépt.** et **IOTA**, remplis par la recherche d'indicatif (le département se déduit du code postal).
- Opération › Compléter les QSO remplit aussi l'État ou le département des anciens QSO.
- Mode d'emploi mis à jour (chapitres 6 et 24).

## OndeLog 0.32.0

**Nouveautés**

- **Fiche de préparation** (Opération › Fiche de préparation) : liste du matériel à cocher (personnalisable), carte du parc ou du sommet (OpenStreetMap gardée pour le terrain, carte simplifiée sans internet), références voisines, lever et coucher du soleil sur place, créneaux conseillés par bande, notes, et fiche A4 en PDF.
- Mode terrain : le **nom et le QTH de la station contactée** s'affichent à côté du pays, en grand ; la recherche en cours ou son erreur aussi.
- Mode d'emploi mis à jour (chapitres 4 et 9).

## OndeLog 0.31.0

**Nouveautés**

- **Auto-spot** (Opération › Auto-spot) : pendant une activation POTA, SOTA ou WWFF, spot automatique au premier QSO puis à chaque changement de fréquence ou de mode. Une petite requête par spot, rien entre deux QSO.
- POTA sans compte ; SOTA avec votre compte SOTAwatch ; WWFF par le cluster Spotline.
- Boutons « Spotter maintenant » et « QRT », commentaire personnalisé, journal des envois.
- Mode d'emploi mis à jour (chapitre 9).

## OndeLog 0.30.0

**Nouveautés**

- **GPS** (Station › GPS et références proches) : souris GPS USB ou port série (trames NMEA), ou gpsd sous Linux. Locator à 6 caractères, coordonnées, altitude, satellites.
- Le locator s'écrit dans l'activation en cours (ou le profil) en un clic, ou automatiquement quand vous changez de carré.
- **Parcs, sommets et réserves les plus proches** avec leur distance ; « Nouvelle activation » prépare la fiche de l'opération toute remplie.
- Mode d'emploi mis à jour (chapitre 9).

## OndeLog 0.29.0

**Nouveautés**

- **Batterie du PC** (portable, Linux et Windows) et **tension du poste** lue par le CAT (Icom, Yaesu FT-991/991A, FT-710, FTDX10, FTDX101, rigctld) dans la barre d'état et en mode terrain.
- **Alerte batterie faible** : PC sous 20 %, poste sous 11,8 V ; seuils réglables dans Paramètres › Général.
- Mode d'emploi mis à jour (chapitre 4).

## OndeLog 0.28.0

**Nouveautés**

- **Mode terrain** (Affichage › Mode terrain, ou F11) pour le portable : écran épuré noir sur blanc lisible en plein soleil, très gros caractères, gros boutons de bande et de mode, compteur de l'activation (« encore 3 pour valider »), doublons signalés, six derniers QSO.
- Saisie au clavier seul : Entrée enregistre, Échap efface, Tab champ suivant, F2 mode, F3 / F4 bande, F11 quitte.
- Mode d'emploi mis à jour (chapitre 4).

## OndeLog 0.27.0

**Nouveautés**

- **Interface en anglais** : Affichage › Langue / Language (ou Paramètres › Général). Changement immédiat, sans redémarrage, gardé par PC. Menus, fenêtres, messages et bulles d'aide sont traduits ; les QSO, fichiers ADIF/Cabrillo, cartes QSL et diplômes ne changent pas.
- Mode d'emploi mis à jour (chapitre 4). Il reste en français.

## OndeLog 0.26.0

**Nouveautés**

- **Audio d'émission** (menu Trafic) : puissance, gain micro, processeur et son niveau, égaliseur micro (Yaesu), écoute de l'émission, VOX et son gain, lus et réglés par le CAT (Yaesu, Icom, Kenwood, Elecraft, rigctld). Ces réglages passent aussi par l'accès à distance.

**Corrections**

- Icom : les ordres acceptés par le poste (split, tonalité, PTT, CW…) ne sont plus signalés à tort comme sans réponse.
- Mode d'emploi mis à jour (chapitre 5).

## OndeLog 0.25.0

**Nouveautés**

- **Accès à distance** (menu Réseau) : un PC relié au poste sert de station, un autre PC OndeLog le pilote d'ailleurs (autre pièce, autre ville) : fréquence, mode, PTT, CW, mémoires vocales, satellites, avec l'audio de réception et la phonie.
- Mot de passe jamais transmis (défi-réponse HMAC-SHA256), adresse bloquée 10 minutes après 5 erreurs, PTT coupé si le distant se déconnecte ou si son audio s'arrête plus de 3 secondes.
- Paramètres › Poste : nouveau choix « Station OndeLog distante ».
- Mode d'emploi mis à jour (chapitre 5).

## OndeLog 0.24.0

**Nouveautés**

- **Satellites** (menu Trafic) : passages au-dessus de votre locator (24 h pour un satellite, 12 h pour tous), position en temps réel (azimut, élévation, distance), orbites CelesTrak et transpondeurs SatNOGS gardés sur le PC.
- **Suivi d'un satellite** : le poste passe en split (réception VFO A, émission VFO B), dans le bon mode et avec la tonalité CTCSS, et la correction Doppler est envoyée chaque seconde. Dans un transpondeur linéaire, tourner le VFO déplace aussi l'émission.
- **Rotor** : suivi du satellite en azimut et en élévation (nouvelle case « Rotor azimut + élévation » pour GS-232 et rotctld).
- **Carnet** : les QSO faits pendant le suivi reçoivent PROP_MODE = SAT, SAT_NAME (ARISS pour l'ISS), FREQ_RX et BAND_RX, comme le demande LoTW.
- Mode d'emploi mis à jour (chapitre 15).

## OndeLog 0.23.0

**Nouveautés (menu Affichage)**

- **Mode nuit** : tout l'écran en rouge sur fond noir pour préserver la vision nocturne en portable.
- **Mode compact** : saisie, fréquence du poste en gros et derniers QSO seulement, dans une fenêtre réduite.
- **Alertes de propagation** : fenêtre d'alerte pour le sporadique E (6 m, 4 m, 2 m en Europe), l'aurore, les orages magnétiques (K ≥ 5) et les bandes HF qui s'ouvrent. Données hamqsl.com relues toutes les 30 minutes.
- **Propagation et alertes…** : flux solaire, indices A et K, bandes de jour et de nuit, alertes de la session.
- Mode d'emploi mis à jour (chapitre 4).

## OndeLog 0.22.1

**Corrections**

- **Club Log** : l'envoi utilise la nouvelle API de Club Log avec un **jeton** (token « cl_… ») créé sur clublog.org, menu Settings › API › Tokens. L'e-mail, le mot de passe et la clé API ne sont plus demandés.
- Paramètres › QSL en ligne : les textes d'exemple sont en gris italique pour ne plus les confondre avec une valeur saisie ; aide sur le lieu de station TQSL (Station › Add Station Location).
- Mode d'emploi mis à jour (chapitre 22).
