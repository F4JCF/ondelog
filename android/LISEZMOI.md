# OndeLog Android

Appli de terrain d'OndeLog : saisie des QSO en activation, locator GPS, spots, et synchronisation avec les PC
(réseau local, même protocole que `src/sync.rs`) et par Nextcloud (même format que `src/cloudsync.rs`).

Kotlin + Jetpack Compose, minSdk 26 (Android 8), aucune dépendance aux services Google.

## Compiler

```
cd android
echo "sdk.dir=/chemin/vers/android-sdk" > local.properties
./gradlew testDebugUnitTest assembleRelease
```

Signature : `android/keystore.properties` (hors dépôt : storeFile, storePassword, keyAlias, keyPassword), ou les secrets
`ONDELOG_KEYSTORE_B64` / `ONDELOG_KEYSTORE_PASSWORD` dans la CI (`.github/workflows/android.yml`). Sans clé, l'APK est
signé avec la clé de débogage (impossible alors de mettre à jour par-dessus un APK signé avec la vraie clé).

## Licences

Réglages › Licences affiche `app/src/main/assets/licences.txt` et `gpl.txt`. Après tout changement de
dépendance, relancer `python3 tools/licences_android.py` (depuis la racine du dépôt) : le test
`licencesAJour` échoue sinon.

## Bancs d'essai avec l'appli PC

- Réseau local : `ONDELOG_BANC=/tmp/banc cargo test --release -- --ignored banc_android` à la racine, puis
  `ONDELOG_BANC=/tmp/banc ./gradlew testDebugUnitTest --rerun-tasks` ici.
- Nextcloud : un serveur WebDAV (ex. `wsgidav`, utilisateur jm / app-pass) puis, avec `ONDELOG_TEST_DAV=http://…`
  et `ONDELOG_BANC`, alterner `./gradlew testDebugUnitTest --tests '*cloudInterop'` et
  `cargo test --release -- --ignored banc_cloud_pc`.

Garder le format des données identique des deux côtés (champs de `Qso`, fichiers `synchro/<appareil>/T-F.json`).
