# Fleet Reader

Fleet Reader is a feed reader for following news sites, blogs, and other publications in one place.
Subscribe to the sites you read, browse their latest articles, and keep track of what you've read.

On a computer, your subscriptions, article list, and reader sit side by side. On a phone, tap a
subscription to see its articles, then tap an article to read it.

<p align="center">
  <img src="https://fleet-reader.app/gallery/macos-appkit/en/timeline.png"
       width="760" alt="Fleet Reader on Mac, with subscriptions, articles, and the reader side by side">
</p>

- Follow RSS, Atom, and JSON feeds, and organize subscriptions into collections.
- Browse today's articles or catch up on everything unread.
- Search your articles and star the ones you want to keep.
- Read articles in the app, load full articles when the site allows it, or open them in your browser.
- Adjust text size, fonts, and colors, and choose a light or dark appearance.
- Bring your subscriptions from another reader, or take them with you, using OPML import and export.

Fleet Reader fetches feeds directly from the sites you follow and stores your library on your device.
You can read without an account. Under **Settings → Sync**, you can use experimental sync to share subscriptions, read
status, and stars across devices through a server you choose.

Fleet Reader runs on Mac, Windows, Linux, iPhone, iPad, Android, HarmonyOS, and the web.
See the [releases](https://github.com/Fleet-Reader/Fleet-Reader/releases) for downloads.

Built with [Day](https://daybrite.dev). Fleet Reader is open source under the
[GNU General Public License, version 2 or later](LICENSE.txt).

## Opening feed links

Choose Fleet Reader as your system’s handler for `feed:` links. Opening
`feed://example.org/feed.xml` brings up **New Feed** with the address filled in.
Choose **Verify** to preview the feed, then **Subscribe** to add it. You can cancel
without changing your subscriptions.

Fleet Reader also accepts `feeds:`, `rss:`, `atom:` and `web+feed:`. An explicit
HTTP or HTTPS address inside a feed link takes precedence. Installed web apps
can register `web+feed:` in browsers that support protocol handlers.

## Recommended feeds

The feeds a new reader is offered are not compiled in. They are the list in
`website/public/recommended-feeds.json`, published at
<https://fleet-reader.app/recommended-feeds.json> and fetched at every launch, so the list can
change without an app release. The format is described at the top of `src/recommended.rs`: each
feed has a stable `id`, a `url`, a `name` and `description` that are either one string or a map
from language tags to strings, an optional `category`, an optional `starter` flag that
preselects it, and optional `locales`, which offer the feed only to readers with a matching
language anywhere in their device's preferred languages. A range such as `en-GB` offers a feed
to one country's readers; a bare language such as `fr` offers it to every reader of French.

`resource/assets/recommended-feeds.json` is the same file, bundled for a first launch with no
network; a test fails when the two differ. The app keeps the last list it fetched. An entry
the app cannot read is skipped without costing the rest of the list.

To try a list before publishing it, serve `website/public/` locally and build the app against
it:

```sh
python3 -m http.server 4324 --bind 127.0.0.1 --directory website/public
adb reverse tcp:4324 tcp:4324   # Android only
FLEET_RECOMMENDED_URL=http://127.0.0.1:4324/recommended-feeds.json day launch -t ios-uikit -t android-material
```

## Background refresh and unread badges

On iPhone, iPad and Android, the operating system can wake Fleet Reader to fetch articles and
sync WebDAV reading state. **Refresh Feeds** controls the schedule. Automatic requests an hourly
wake and uses each publisher’s history to decide which subscriptions are due. The system chooses
the actual wake time. Each device remembers the feeds it attempted, including interrupted requests.
The next wake prioritizes overdue feeds that have waited their turn and honors publisher retry times.

During a mobile wake, a due WebDAV sync gets the first opportunity to exchange read and unread
changes. Fleet Reader updates the badge after that pass, then selects due feeds from the updated
subscription list and fetches up to four at once. It updates the badge again if the count changes.
A skipped or failed sync gives the remaining time to publishers. If WebDAV uses the full
23-second work budget, publisher checks wait until another opportunity. Foreground sync handles
remote cleanup. Each device obtains new articles directly from their publishers.

The unread app icon badge is enabled by default. Change it under **Settings → Articles**, or tap
the info button in a feed and turn off that feed’s contribution. Android uses a silent
notification to carry the count. The launcher determines whether it displays a number or a dot.

Open **Settings → Sync → Activity Log** to see recent feed refreshes, WebDAV syncs and
scheduling errors. Each new WebDAV transfer shows its duration and object payload bytes sent and
received. Completed passes also show the number of sync records uploaded and downloaded.
Select a color-coded entry to inspect its details. The log keeps up to 1,000 entries on this device and supports filtering and copying.

**Automatic sync interval** defaults to 15 minutes on each device. Choose 1, 5, 15, 30 or 60
minutes in Sync settings. Feed refreshes, local edits and background wakes share this
interval and respect longer server retry delays. **Sync Now** starts a pass immediately.

**Allow limited networks** in Sync settings defaults to on for each device. It allows
**Sync Now** and manual refreshes to sync over cellular, personal hotspots and Low Data
Mode. Scheduled and background sync wait for an unrestricted connection.

On iOS, open Fleet Reader once while unlocked after upgrading so it can update the
Keychain protection for an existing WebDAV password. After a restart, unlock the device once
before expecting authenticated background sync.

## Sync diagnostics for developers

Fleet Reader reads the applied frontier and pending upload count with
`day_sync::Replica::progress`. A background wake can check `pending_uploads`
without decoding the library. The app uses `day_sync::Error::retry_delay` to
honor server retry delays and pause automatic retries for permanent failures.

WebDAV sync records bounded, local diagnostics in `webdav-diagnostics.json` alongside
`library.db`. The file retains the last 16 attempts and the last failed attempt separately,
so successful polling and app restarts do not immediately erase the evidence. Each completed
attempt records the app version/platform, HTTP provider, manual/automatic trigger, duration,
error category, HTTP status when available, transport category, ambiguous-write outcome,
server retry delay, next scheduled attempt, replica frontiers, pending uploads, report counters
and the last 16 completed storage operations. Raw platform error messages, credentials,
server URLs, resource names and article content are omitted. The file is capped at 512 KiB;
file reads and atomic replacement writes run off the UI thread. Diagnostic I/O failure does
not turn a successful sync into a failure.

The start of an attempt is persisted before sync begins. A previous start without a recorded
completion is labelled `completion_not_recorded` on the next attempt; this can mean process
termination or failure to save the completion, and is not proof of a network error. Operations
are retained in memory until completion, so a killed or permanently stalled attempt does not
have a persisted per-request trace. Credential/setup failures before a replica starts syncing
are also outside this recorder. These limitations need separate lifecycle/network tracing.

When investigating a failure, preserve this file before resetting an account, together with
the visible status, app build, network type and approximate incident time. Compare frontiers
between devices to distinguish unpublished changes from a stalled download or display update.
Use disposable synthetic data for fault injection; never damage a real reading library.
The day-sync repository's `scripts/stress.py` and reliability section in
`docs/protocol-reference.md` describe deterministic replay and the broader device/server gates.

## Release dependency policy

Keep external pre-1.0 Day crates at `"0.*"` and check in `Cargo.lock`.
Dependabot proposes compatible updates daily. CI builds the checked-in crates.io lock on
pushes, pull requests and releases. Before a release, stage the version or build-number
change, run `git day-lock refresh`, review and stage `Cargo.lock`, then run `git day-lock check`.
Committing or pushing requires the maintainer’s explicit permission.

[Shared release policy and one-time hook setup](https://github.com/daybrite/actions/blob/v1/README.md#app-release-dependencies)

## Resource license

Original artwork and other app-owned resources, including translations, icons, audio, and data, are licensed under [Creative Commons Attribution-ShareAlike 4.0 International](https://creativecommons.org/licenses/by-sa/4.0/) (`CC-BY-SA-4.0`). Third-party resources retain their own licenses and attribution.
