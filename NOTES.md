## OndeLog 0.11.0

**Nouveautés**

- **Modes numériques FT8 et FT4** (Trafic › Modes numériques) :
  - décodage de chaque créneau directement dans OndeLog, sans WSJT-X (décodeur libre ft8_lib) ;
  - tableau des stations : heure, rapport en dB, DT, fréquence audio, message, pays avec drapeau, distance ; CQ en vert, messages qui vous sont adressés en rouge ;
  - réponse à une station par double-clic, appel CQ, choix du 1er ou du 2e créneau et de la fréquence audio d'émission ;
  - séquence automatique comme WSJT-X (report, R-report, RR73, 73), relance du CQ au choix, notation automatique du QSO au carnet ;
  - émission par la carte son du poste (sortie et niveau réglables), PTT par le CAT ;
  - sécurité : la séquence automatique ne déclenche jamais l'émission d'elle-même, et l'émission s'arrête après 6 envois sans réponse.
- Bouton « Aller » : place le poste sur la fréquence FT8/FT4 de la bande, en USB données.

**Modifications**

- Mode d'emploi : nouveau chapitre « Modes numériques FT8 et FT4 » et deux lignes de dépannage.
- Licences : ft8_lib (MIT) et KISS FFT (BSD) ajoutées.
