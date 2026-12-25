# From Waterway to Wavelope

The app was called Waterway until 25 December 2026. Commits before that day, their messages and the comments in shipped migrations keep the old name.

## What changed

| | Waterway | Wavelope |
|---|---|---|
| Bundle ID | `sk.klevo.waterway` | `com.wavelope`, from wavelope.com |
| Database | `~/Library/Application Support/Waterway/` | `~/Library/Application Support/Wavelope/` |
| Log | `~/Library/Logs/Waterway/Waterway.log` | `~/Library/Logs/Wavelope/Wavelope.log` |
| Settings file | `~/.config/waterway/config.toml` | `~/.config/wavelope/config.toml` |
| Keychain service | `Waterway: SERVER` | `Wavelope: SERVER` |
| Environment | `WATERWAY_*` | `WAVELOPE_*` |
| Records' mailbox | Waterway | Wavelope |
| Records' header | `X-Waterway-Record` | `X-Wavelope-Record` |
| Where a thread was | `waterway_trashed_from_…` and the like | `wavelope_trashed_from_…` |

## On the server

What Waterway wrote is still read: a record with either header, a keyword with either prefix. New ones are written with the new names. The records' mailbox is renamed at the first sync, but only by a database that already has records on the server. A new database doesn't take a mailbox called Waterway for its own, as it can't know whose it is, and would show the records in it as mail. So connect a database moved from Waterway first, and any other after it.

## On a Mac

Nothing local is carried over by the app. To move, once for each Mac:

1. Quit Waterway, and keep it closed from here on: it would make its mailbox on the server again.
2. Before Wavelope is opened for the first time, move the database and the settings file:

   ```sh
   mv ~/Library/Application\ Support/Waterway ~/Library/Application\ Support/Wavelope
   mv ~/.config/waterway ~/.config/wavelope
   ```

3. Run `script/install` and open Wavelope.
4. Enter the token again in Settings, under Account. The old one can be deleted in Keychain Access.
5. Once mail comes in and the mailbox on the server is called Wavelope, move `Waterway.app` to the Trash.

Attachments downloaded before the move are downloaded again as they're opened, as the database has their old paths. A file attached to a draft and not uploaded yet has to be attached again, so let Waterway finish syncing before step 1.

A local Stalwart started from a checkout called Waterway has the same port: stop it with that checkout's `script/stalwart down` before `script/stalwart up` here.
