# Privacy and local data

VoxTrack processes speech, camera frames and participant matches on the computer. There is no account, cloud recognition endpoint or external face search. Get agreement from everyone before using the microphone or camera. Ask separately before enrolling someone or retaining audio. A checkbox records the operator’s confirmation. The app cannot verify who consented, perform liveness checks or determine whether the use is lawful in a particular jurisdiction.

## What happens during a session

- Opening the desktop lists available devices. **Start preview** opens the camera and can run face detection. It does not open a microphone or create a transcript. **Start recording** starts an audio session and optionally the camera.
- Camera frames, crops, audio buffers and in-progress recognition results exist in process or GPU memory. The desktop does not write webcam video or face photos to disk. A temporary track number does not create a named profile. An assigned name can be saved as part of a transcript even if the participant is never enrolled.
- Automatic face recognition starts disabled. When enabled with active profiles, SFace computes comparison vectors for visible faces, including people who might have no profile. Consider this before bringing anyone else into view. Disable matching or turn the camera off if appropriate.
- Dimming or motion can trigger another local comparison for a recently confirmed match. In steady dim light the original and brightened views must both keep matching to renew a name. VoxTrack adjusts only the current crop in memory. The adjusted view cannot introduce a name, switch profiles or add enrollment samples. The performance display counts checks without retaining a history of individual similarity scores.
- Enrollment requires explicit confirmation, a selected visible face and four consistent samples. Up to 24 samples can be stored in a profile. Failed recognition leaves a temporary label. A visual match can be wrong. Treat the results as editing suggestions and never as an authentication signal.
- Final lines are saved automatically. Audio retention is off by default. When enabled, it writes unencrypted 16 kHz mono PCM to a WAV from the start of the session, including pauses. The setting is independent of transcript storage. An interrupted application can leave partial files and an unfinished session.

**One speaker** keeps the pending name in memory until you start a recording, clear it, change storage locations or quit. The name becomes part of the saved transcript and exports. It creates no enrollment, face template or persistent link to a profile. Selecting this mode leaves camera and recognition settings unchanged. For microphone-only use, choose **Audio only**.

## Where the files live

The default Windows folder is `%LOCALAPPDATA%\VoxTrack\data`. On Linux the default is `$XDG_DATA_HOME/voxtrack` or `~/.local/share/voxtrack`. **Settings → Storage → Local storage** changes the active folder for data and models. Existing files are left in the original folder. The settings file stays at the default location so the app can find the chosen directory next time.

| File | Contents | Protection |
| --- | --- | --- |
| `settings.json` | Device choices, storage path, language, inference and retention preferences | Plaintext, no enrollment vectors or transcript text |
| `participants.sqlite` | Local profile ID and consent timestamp, plus protected name, status and SFace samples | Each profile payload is encrypted |
| `sessions.sqlite` | Session ID, times, duration, completion and recording flags, capture issue counts, segment order, plus protected speaker labels, transcript and word details | Each segment payload is encrypted |
| `recordings/session-<id>.wav` | Optional microphone audio | Plaintext |
| `models/` | User-selected model files, temporary files during import | SHA-256 verified, no personal data expected |
| `.voxtrack.lock` | Empty lock file to guard against two desktop writers | May remain after exit. The OS releases the lock |
| Chosen export location | TXT, Markdown, JSON, CSV, SRT or WebVTT | Plaintext, including speaker names. JSON and CSV may also expose local identity numbers. JSON includes available capture diagnostics and the reason a label was withheld |

Neither the full SQLite files nor their metadata are encrypted as a whole. Store them in a private local folder, restrict other users' access and use disk encryption. Avoid cloud-sync and shared folders. System paging, crash dumps, backups, screen capture, clipboard history and software with access to the signed-in user can expose data. Keep diagnostics and test output private. The test-only desktop QA mode saves screenshots and isolated sample data under an explicit test folder.

## Windows protection

The app serializes and protects individual payloads before passing them to SQLite. Windows [DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) runs in the current-user scope with an additional row-specific context. Protection normally depends on the Windows user and computer. Other processes under that account may be able to decrypt data. Copying a database to another machine or reinstalling Windows can make old rows unreadable. Plan any migration before removing the original account. Store any deliberately exported copies separately and securely.

## Linux key management

The Linux implementation requires `VOXTRACK_KEY` to hold 32 random bytes encoded as 64 hexadecimal characters. It uses XChaCha20-Poly1305, a fresh nonce and authenticated row context. Store a stable key in the local secret service, outside the data folder. Losing it prevents recovery. A process environment can be exposed to other processes with sufficient permissions. Avoid shell history, source files, command-line literals and logs.

For a new local account with a working Secret Service, [secret-tool](https://manpages.debian.org/bookworm/libsecret-tools/secret-tool.1.en.html) and [OpenSSL](https://docs.openssl.org/3.0/man1/openssl-rand/), run the first block **only once**, before any profiles or sessions. First unlock the keyring and verify there is no previous VoxTrack entry. A failed lookup can mean the service is unavailable. The store command can replace a matching entry. Never use this setup block to recover existing data. Back up the keyring securely.

```sh
if ! secret-tool lookup application VoxTrack purpose storage >/dev/null; then
    openssl rand -hex 32 | tr -d '\n' |
        secret-tool store --label='VoxTrack local data' application VoxTrack purpose storage
fi
```

Retrieve the same key on each launch. This shell example has not been run on Linux.

```sh
(
    VOXTRACK_KEY="$(secret-tool lookup application VoxTrack purpose storage)" || exit 1
    export VOXTRACK_KEY
    exec ./target/release/voxtrack
)
```

## Deletion and retention

- **Participants** can disable a profile while preserving its encrypted samples. Deleting a profile removes the profile and all its samples. **Settings → Storage → Clear all participants** applies to all profiles in the current storage folder. Previously saved speaker labels stay in transcripts. Edit or delete those sessions separately.
- **History → Delete session** removes the session, its transcript and associated managed WAV. The retention setting applies only to managed recordings. At startup, expired audio is removed using the session start date. Options are 1, 7, 30 or 90 days or **Until deleted**. The initial setting is 30 days if audio is enabled. Files in other storage folders are unaffected.
- SQLite connections enable [secure_delete](https://www.sqlite.org/pragma.html#pragma_secure_delete) for ordinary rows and use rollback journals. The app cannot guarantee physical erasure on SSDs, file-system snapshots or backups. Exported files, copied recordings and separate test directories are outside retention.
- Uninstall preserves settings, models and saved data. To clear a computer, remove the relevant sessions and profiles, close the app, then review the default folder, any alternate folders, exports and backups separately.

## Network boundary

Only the model manager’s explicit download path makes application requests. It uses HTTPS for pinned model sources and checks byte counts and SHA-256 digests before replacing files. The hosting service sees the requested model and network metadata. Offline import never switches to a download. The application does not send recordings, faces, embeddings or transcripts to those services.

The desktop requests a shared ONNX Runtime environment with telemetry disabled. Microsoft’s prebuilt [ONNX Runtime](https://github.com/microsoft/onnxruntime/blob/v1.24.4/Privacy.md) and [DirectML](https://www.nuget.org/packages/Microsoft.AI.DirectML/1.15.4) have their own diagnostic and license terms. Windows and drivers also have separate settings. See `THIRD-PARTY-NOTICES.txt` in the Windows package. An offline deployment can import verified files and run with networking disabled. No system-wide packet capture or telemetry audit has been performed.
