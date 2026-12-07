# 20. A Backup place can be the person's Google Drive, reached through Drive's API

Status: accepted (2026-11-29). Amends ADR 0017, which rejected the Drive API.

## Context

ADR 0017 made every Backup place a folder, so Argus never signed in anywhere and Google Drive worked only through Google's desktop app. Greg asked on 2026-11-29 for something simpler for people who don't run that app: "you could sign in with Google Drive and then Argus would make a folder there and curate a backup for you". The rule against API keys stands, but on the decision card the same day he chose "Yes, one public Argus ID": Argus ships one Google OAuth client for installed apps.

## Decision

A Backup place may name a signed-in Google account (`google_drive: {account}`) instead of a folder. Everything else follows ADR 0017. The copy keeps the same layout, `Argus-Backup/<copy name>/` in the top of My Drive, with the same manifest, the same never-delete rule and the same Queue job, and it can be downloaded and opened as a Library.

- **Sign-in.** OAuth for installed apps: the browser, a loopback redirect, and PKCE. The scope is `drive.file`, so Argus sees and changes only the files it made and nothing else in the person's Drive. That scope also needs no Google security review. The client ID and its secret are built in at release from `~/.config/argus/google-oauth.json` on Greg's Mac (`option_env!`). They are never in Hydra or the public mirror. Google treats a desktop client's secret as public, and it grants nothing without the person's consent. Refresh tokens are kept in the macOS Keychain, one item per account. A build without the client says Drive sign-in is off.
- **Checking without downloading.** Each file is hashed as it is read: MD5 for Drive and blake3 for the manifest. It goes up as a resumable upload in 16 MB pieces that pick up from what Drive already has. It counts only once Drive reports the same size and MD5. A copy whose MD5 comes back wrong goes to the bin and is retried on the next run. The monthly check compares Drive's own size and MD5 for every file in the manifest, so it downloads nothing.
- **Never deletes.** `library.db` and the manifest are replaced as new revisions, which Drive keeps. Argus moves only two kinds of file to the bin: its own upload that came back wrong, and dated database copies past the place's keep. A run killed before its manifest was saved finds each upload by name next time. It adopts the upload only if the size and MD5 match, and leaves any different file alone and reports it.
- **Space.** A run first asks Drive for its free space. If the backup won't fit, it stops before uploading anything and says so.

`engine/tests/backup_drive.rs` drives all of this against a fake Drive.

## Considered and rejected

- **Each person brings their own OAuth client,** as Google Photos export does. That takes ten minutes in Google Cloud's console, and almost nobody would finish it.
- **The full `drive` scope.** It would let Argus read a Drive folder the person made. It also means a security review, and it gives Argus access to everything in their Drive.
- **Only the Drive desktop app (ADR 0017 alone).** That stays, and it is still the choice for people who already sync. It can't tell when Google has actually uploaded a file, though, and it uses a second copy's worth of local disk while the upload waits.

## Settings (2026-12-01)

Greg approved the mockup ("Build it as mocked", 2026-12-01). Settings › Storage and backup › Add a backup lists Google Drive first when the build has the OAuth client: before sign-in it explains the drive.file scope and offers "Sign in with Google…"; after, Copies, Runs and a first-backup estimate from Drive's quota at an assumed 6 MB/s upload (**Proposed**). A Drive place whose account is signed out says "sign in again", that nothing in Drive was touched, and offers the sign-in; a signed-in one offers "Sign out of Google".
