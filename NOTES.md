## OndeLog 0.13.0

**Nouveautés**

- **SSTV** (Trafic › SSTV), les images à balayage lent :
  - réception avec reconnaissance automatique du mode (Robot 36 et 72, Martin 1 et 2, Scottie 1, 2 et DX, PD 120 et 180) ;
  - décodeur slowrx : l'image est redressée à la fin de la réception et sort bien même avec un signal faible ;
  - mode imposé au choix, pour recevoir une image dont l'en-tête s'est perdu dans un évanouissement ;
  - chaque image reçue est enregistrée en PNG (dossier sstv des données d'OndeLog) ;
  - émission d'une image au choix, ou de la dernière reçue, avec un texte incrusté ({CALL} DE {MYCALL}…), dans 10 modes ;
  - boutons de bande vers les fréquences SSTV habituelles (14,230 MHz…).

**Modifications**

- Mode d'emploi : nouveau chapitre « SSTV (images) ».
