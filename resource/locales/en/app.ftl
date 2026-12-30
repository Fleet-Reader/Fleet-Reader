# SPDX-License-Identifier: CC-BY-SA-4.0

language_name = English
app_title = Fleet Reader
nav_all_unread = All Unread
nav_all_articles = All Articles
nav_starred = Starred
timeline_empty = No articles
timeline_synchronizing = Articles synchronizing…
timeline_empty_unread = All caught up
settings_extensions = Extensions
extension_youtube = YouTube
extension_youtube_enable = Show video controls in articles
extension_youtube_auto = Load the player automatically
extension_youtube_note = Loading a player connects to YouTube. Leave automatic loading off to choose when to connect. Private browsing always waits for you to load the player.
extension_youtube_fallback = Use Watch on YouTube to open the video. This web engine does not support inline playback.
reader_load_player = Load video player
reader_youtube_player = YouTube video player
reader_watch_on_youtube = Watch on YouTube
reader_empty = Select an article
reader_no_content = This article has no content. Open it in your browser to read it.
search_placeholder = Search articles
subscribe_heading = Add a subscription
subscribe_placeholder = Feed or site URL
subscribe_action = Subscribe
refresh_action = Refresh
toggle_read = Toggle Read/Unread
refresh_progress = Refreshing { $done } of { $total }…
list_status_updated_now = Updated just now
list_status_updated_minutes = { $minutes ->
    [one] Updated { $minutes } minute ago
   *[other] Updated { $minutes } minutes ago
}
list_status_updated_time = Updated at { DATETIME($when, timeStyle: "short") }
list_status_updated_date = Updated { DATETIME($when, dateStyle: "medium") }
mark_all_read = Mark All as Read
mark_all_read_title = Mark All as Read?
mark_all_read_message = Mark all articles in “{ $scope }” as read?
mark_read = Mark as Read
mark_unread = Mark as Unread
star = Star
unstar = Unstar
article_state_unread = Unread
article_state_starred = Starred
unsubscribe = Unsubscribe
unsubscribe_feed = Unsubscribe…
unsubscribe_feed_title = Unsubscribe from “{ $name }”?
unsubscribe_feed_message = Its articles leave your library too.
opml_heading = Subscriptions file
opml_import = Import OPML…
opml_export = Export OPML…
feeds_count =
    { $count ->
        [one] { $count } feed
       *[other] { $count } feeds
    }
nav_today = Today
nav_smart_feeds = Smart Feeds
nav_feeds_section = Feeds
# The feeds in no collection, and a collection: its name and how many feeds it holds.
nav_feeds_section_total = Feeds ({ $count })
nav_collection_section = { $name } ({ $count })
menu_file = File
menu_go = Go
menu_new_feed = New Feed…
menu_new_collection = New Collection…
menu_refresh = Refresh
menu_import = Import Subscriptions…
menu_export = Export Subscriptions…
menu_next_unread = Next Unread
menu_feed = Feed
menu_refresh_feed = Refresh Feed
new_feed_title = New Feed
new_collection_title = New Collection
new_collection_placeholder = Collection name
collection_menu = Collection
collection_none = None
collection_new = New Collection…
rename_collection_title = Rename Collection
rename_feed_title = Rename Feed
feed_name_placeholder = Feed name
menu_rename_feed = Rename Feed…
rename_feed = Rename…
feed_name_label = Name
delete_collection_title = Delete “{ $name }”?
delete_collection_message = Its feeds stay subscribed, outside any collection.
collection_name_taken = A collection named “{ $name }” already exists.
collection_ok = OK
unread_count = { $n ->
    [0] No unread
    [one] { $n } unread
   *[other] { $n } unread
}
untitled = Untitled
menu_article = Article
menu_mark_read = Mark as Read
menu_mark_unread = Mark as Unread
menu_star = Mark as Starred
menu_unstar = Mark as Unstarred
menu_open_in_browser = Open in Browser
menu_open_in_external_browser = Open in External Browser
nav_tags_section = Tags
nav_settings = Settings
tag_action = Tag…
tag_prompt_title = Tag Article
tag_prompt_placeholder = Tag name (again to remove)
delete_tag = Delete Tag
delete_tag_title = Delete the tag “{ $name }”?
delete_tag_message = This removes the tag from every article that uses it. The articles stay in your library.
menu_tag = Tag Article…
settings_articles = Articles
settings_reader = Reader
settings_browser = Browser
settings_feeds = Feeds
settings_retention_label = Keep articles
settings_retention_note = Limits Feedbin history downloads. Read articles older than this period are removed at launch and when this setting changes, using their publication date (arrival date if undated). Unread, locally starred, and tagged articles are always kept.
retention_30 = For one month
retention_90 = For three months
retention_180 = For six months
retention_365 = For one year
retention_forever = Forever
retention_pruned = Removed { $n } old articles

time_now = now
time_minutes = { $n }m
time_hours = { $n }h
time_days = { $n }d
timeline_date = { DATETIME($when, dateStyle: "medium", timeStyle: "none") }
article_date = { DATETIME($when, dateStyle: "long", timeStyle: "short") }

settings_browser_label = Open web links in
settings_browser_embedded = Embedded Browser
settings_browser_embedded_note = A site you sign in to in the embedded browser stays signed in for Load Full Article. Other links use their system application.
settings_browser_system = System Default
settings_browser_default = System Default ({ $name })
settings_browser_note = This choice applies to Fleet Reader. Other links use their system application.
settings_browser_unavailable = Links use your default browser. Change it in the device’s system settings.

menu_increase_text_size = Increase Text Size
menu_decrease_text_size = Decrease Text Size
settings_reader_size = Text size
settings_reader_percent = { $value }%
settings_reader_font = Font
settings_reader_default_font = System Font
settings_reader_font_note = Recommended fonts appear first, followed by all available fonts.
settings_reader_background = Background color
settings_reader_text = Text color
settings_reader_reset = Reset Styles
settings_reader_reset_note = Restore System appearance, two preview lines, and default list and reader sizes, reader font, and colors.

settings_preview_lines = Preview lines
settings_preview_none = No preview
settings_preview_lines_count = { $count ->
    [one] 1 line
   *[other] { $count } lines
    }

settings_list_size = Text size
settings_list_percent = { $value }%
menu_reader_view = Load Full Content
reader_view_failed = Couldn’t Load Full Article
reader_view_error_details = Show full article loading error
reader_view_loading = Loading full article…
reader_view_network_error = Couldn’t load the full article. Try Load Full Content again or open the original website.
reader_view_too_large = This page is too large for Load Full Content. Open the original website to read it.
reader_view_no_content = No readable article was found. The page may require JavaScript, sign-in, or a subscription. Open the original website to read it.
reader_view_timeout = Loading the full article took too long. Try Load Full Content again.
reader_view_unavailable = Load Full Content is unavailable. Open the original website to read the full article.
reader_browse = Open Page
reader_browse_failed = The full article didn’t load. Open the page to sign in or read it there.
reader_browse_short = This may be only part of the article. Open the page to sign in or read it there.
show_unread_feeds_only = Show Only Unread Feeds
show_all_feeds = Show All Feeds

menu_find_articles = Find Articles…
menu_view = View
menu_show_status_bar = Show Status Bar
menu_hide_status_bar = Hide Status Bar
status_bar_feeds = { $count ->
    [one] { NUMBER($count) } feed
   *[other] { NUMBER($count) } feeds
}
storage_error = { $error }

status_feed_refreshed = Refreshed { $title }
status_feed_failed = Could not refresh { $title }
status_feeds_refreshed = Refreshed { $done } of { $total } feeds — { $failed } failed
status_imported = Imported { $added } feeds ({ $existing } already subscribed)
subscriptions_export_title = Fleet Reader Subscriptions
menu_previous_article = Previous Article
menu_next_article = Next Article
menu_copy_article_link = Copy Article Link
copy_link_failed = The article link could not be copied. Please try again.
dismiss_alert = OK

settings_refresh_feeds = Refresh Feeds
settings_refresh_manual = Manually
settings_refresh_30 = Every 30 Minutes
settings_refresh_60 = Every Hour
settings_refresh_120 = Every 2 Hours
settings_refresh_240 = Every 4 Hours
settings_refresh_480 = Every 8 Hours

settings_refresh_automatic = Automatic
settings_refresh_automatic_note = Automatic checks each feed based on how often and how recently it publishes, from every 30 minutes to once a day.
group_by_feeds = Group by Feeds
move_feed_up = Move Feed Up
move_feed_down = Move Feed Down
settings_collections = Collections
settings_collections_note = Drag collections to set their order in the sidebar. Choose how each one sorts its feeds; with Manual, drag feeds in the sidebar to order them. The default collection holds feeds that are in no other collection: rename it or move it, but it can't be deleted. Deleting another collection moves its feeds there.
collection_default = Default
collection_add = New Collection…
collection_rename = Rename…
collection_delete = Delete
sort_feeds = Sort Feeds
sort_priority = Priority
sort_recently_updated = Recently Updated
sort_name = Name
sort_unread_count = Unread Count
sort_total_count = Total Count
sort_manual = Manual
feed_order_note = Reorder feeds to set refresh priority and article group order. Drag feeds or use Move Feed Up and Move Feed Down.

# Dashboards. Numbers, dates and countdown digits follow the active locale.
dashboard_articles = Articles
dashboard_unread = Unread
dashboard_reading = Reading time
dashboard_publishers = Publishers
dashboard_read = Read
dashboard_number = { NUMBER($value, maximumFractionDigits: 0) }
dashboard_minutes = { NUMBER($value, maximumFractionDigits: 0) } min
dashboard_percent = { NUMBER($value, maximumFractionDigits: 0) }%
dashboard_authors = { $count ->
    [one] One contributing author
   *[other] { NUMBER($count) } contributing authors
    }
dashboard_words_title = Common words
dashboard_words_note = Dimmed words have no matches with your selection.
dashboard_words_empty = Not enough text yet
dashboard_words_selected = Selected: { $words }
dashboard_empty = No stories here yet
dashboard_loading = Loading overview…
dashboard_automatic = AUTOMATIC REFRESH
dashboard_every_minutes = Every { NUMBER($minutes) } minutes
dashboard_every_hours = Every { NUMBER($hours) } hours
dashboard_daily = Once a day
dashboard_interval_range = { $fast } – { $slow }
dashboard_next = Next check: { DATETIME($when, dateStyle: "medium", timeStyle: "medium") }
dashboard_countdown = { NUMBER($hours, minimumIntegerDigits: 2, useGrouping: "false") }:{ NUMBER($minutes, minimumIntegerDigits: 2, useGrouping: "false") }:{ NUMBER($seconds, minimumIntegerDigits: 2, useGrouping: "false") }
dashboard_due = Due for a refresh
dashboard_refreshing = Checking feeds now…
dashboard_manual = Manual refresh is selected. Automatic would use this cadence.
dashboard_fixed = A fixed refresh interval is selected. Automatic would use this cadence.
dashboard_no_schedule = Subscribe to a feed to see its refresh forecast.
feed_failures = { $count ->
    [one] ⚠ 1 feed failed
   *[other] ⚠ { NUMBER($count) } feeds failed
}
feed_failure_detail = { $count ->
    [one] { $reason } · 1 failed check
   *[other] { $reason } · { NUMBER($count) } consecutive failures
}
feed_failure_dns = Couldn’t resolve the server name
feed_failure_timeout = Connection timed out
feed_failure_connect = Couldn’t reach the server
feed_failure_tls = Secure connection failed
feed_failure_insecure = Insecure connection blocked
feed_failure_parse = Unrecognized feed format
feed_failure_http = Server returned HTTP { $status }
feed_failure_restricted = Network access restricted
feed_failure_large = Feed exceeds the size limit
feed_failure_redirect = Too many redirects
feed_failure_other = Couldn’t refresh the feed
feed_failure_retry = Retry
dashboard_backoff = Some feeds are backing off after an error or an origin-requested delay.
dashboard_policy = Feeds that publish less often are checked less often.
dashboard_show = Feed overview
dashboard_checked = Last checked: { DATETIME($when, dateStyle: "medium", timeStyle: "short") }
dashboard_contributors = Named authors

dashboard_refresh_now = Refresh Now


subscribe_invalid = Enter a valid website or feed URL
subscribe_missing = No feed found
subscribe_missing_note = This website does not advertise an RSS, Atom, or JSON feed.
subscribe_choose = Choose a feed
subscribe_choose_note = This website offers several feeds. Select the one you want to follow.
subscribe_candidate = { $title } — { $url }
subscribe_duplicate_title = Already Subscribed
subscribe_duplicate = You already subscribe to “{ $title }” at this address.
subscribe_same_feed_title = Subscribe Again?
subscribe_same_feed = Most of this feed’s stories already arrive through “{ $title }”. It is probably the same feed at another address.
subscribe_anyway = Subscribe Anyway
subscribe_show_existing = Show Feed
subscribe_failed = Could not subscribe to this feed. Check the URL and try again.
cancel_action = Cancel
opml_filter = Subscription lists
opml_import_failed = Import failed: { $error }
opml_read_failed = Could not read the file: { $error }
opml_exported = Exported subscriptions

reader_inline_mode = Inline Reader Mode
reader_inline_mode_note = Show the full article below the feed preview in the same page. Turn this off to replace the preview with the full article.
reader_auto_mode = Auto-load Reader Mode
reader_auto_mode_note = Automatically load full articles when their load button becomes visible. You can override this for each feed. Hiding an article keeps auto-loading enabled when this default is on.
reader_load_full = Load Full Article
reader_hide_full = Hide Full Article


site_preview = Preview or Log In…
site_forget = Forget Site Data
site_label = Site
incognito_mode = Incognito Mode
reader_menu_image_window = Open Image in New Window
reader_menu_image = View Image
reader_menu_link_browser = Open Link in Browser
reader_menu_image_browser = Open Image in Browser
reader_menu_download_image = Download Image
reader_menu_download_started = Downloading { $name }…
reader_menu_download_saved = Saved { $name }
reader_menu_download_failed = The image could not be saved.
site_browser_back = Back
site_browser_forward = Forward
site_browser_close = Close
site_browser_done = Done
site_browser_open_external = Open in Browser
site_data_cleared = Site information forgotten.
site_data_failed = Could not clear site information. Please try again.
site_private_unsupported = Private browsing is unavailable on this platform. Site browsing is disabled in Incognito Mode.

subscribe_verify = Verify
subscribe_preview_note = Verify a feed or website address to preview its articles before subscribing.
subscribe_verifying = Checking feed…
subscribe_preview_ready =
    { $count ->
        [one] One article available
       *[other] { $count } articles available
    }

reader_script_app = App Reader Script…
reader_script_site = Site Reader Script
reader_script_edit = Edit…
reader_script_label = Reader script
reader_script_sites = Manage Site Scripts…
reader_script_new_site = New site…
reader_script_address = Site URL
reader_script_invalid_site = Enter an http:// or https:// site URL without credentials.
reader_script_help = Define function extract(document, url, Readability). Return an object with HTML content and optional title and byline, or null to use Mozilla Readability. Site scripts override the app script; sites match the final article URL’s scheme, host, and port.
reader_script_trust = Install only scripts you trust: they execute JavaScript in the reader. Input and returned HTML are sanitized. Close discards unsaved edits.
reader_script_template = Mozilla Template
reader_script_import = Import…
reader_script_export = Export…
reader_script_filter = JavaScript files
reader_script_import_failed = Could not import the script. Choose a UTF-8 JavaScript file, at most 256 KiB, without NUL characters.
reader_script_remove = Remove Override
reader_script_removed = Override removed. This scope now inherits the app script or Mozilla Readability.
reader_script_save = Save Script
reader_script_saved = Script saved. It will be used the next time full content is loaded.
reader_script_invalid_source = Enter a nonempty script, at most 256 KiB, without NUL characters.
reader_script_failed = The custom reader script failed. Check its extract function and return value, or remove the override in Reader Script settings to restore the default.

# Account synchronization
sync_feedbin = Feedbin
sync_description = Synchronize subscriptions and read/unread status between your devices using Feedbin.
sync_username = Email address
sync_password = Password
sync_sign_in = Sign In
sync_preview = Subscriptions in Feedbin: { $remote }. Eligible local subscriptions: { $local }.
sync_read_state_import = Feedbin’s reading state will be used for synchronized articles. Existing unmatched local history stays on this device.
sync_merge = Also upload my local subscriptions to Feedbin
sync_connect = Connect and Synchronize
sync_cancel = Cancel
sync_account = Connected as { $username }
sync_pending = Changes waiting to synchronize: { $count }
sync_last = Last synchronized: { $time }
sync_never = Not synchronized yet
sync_now = Sync Now
sync_disconnect = Disconnect
sync_disconnect_note = Disconnecting keeps downloaded articles on this device and leaves your Feedbin account unchanged.
sync_auth_error = Sign-in failed or your credentials have expired. Please sign in again.
sync_storage_error = Secure credentials or account data could not be saved. Check that your device’s credential store is available and unlocked.
sync_network_error = Unable to reach Feedbin. Your changes are saved and will be retried.
sync_failed = Some changes could not be synchronized. Your pending changes have been kept. Try again.
sync_working = Synchronizing…
sync_ready = Synchronization is up to date

sync_waiting = Changes are waiting to synchronize…

sync_cancel_transfer = Cancel Synchronization
sync_paused = Synchronization cancelled. Downloaded articles and pending changes are kept. Choose Sync Now to resume.
sync_reset = Clear Local Data and Re-synchronize…
sync_reset_title = Clear local data and re-synchronize?
sync_reset_message = This deletes all local subscriptions, articles, saved reader content, stars, folders, tags, pending changes, and undo history on this device. Unsynchronized changes will be lost. Your Feedbin account, saved login, and app preferences are kept. Nothing is deleted from Feedbin; subscriptions, articles, and read/unread status will be downloaded again.
sync_reset_confirm = Clear and Re-synchronize
sync_progress_preparing = Preparing synchronization…
sync_progress_upload = Uploading local changes: { $done }/{ $total }
sync_progress_subscriptions = Synchronizing subscriptions: { $count } feeds received
sync_progress_read = Synchronizing read/unread status…
sync_progress_articles = Downloading articles: page { $page }/{ $total } · { $articles ->
    [one] 1 new article saved
   *[other] { $articles } new articles saved
    }
sync_progress_articles_unknown = Downloading articles · Pages: { $pages } · New articles saved: { $articles }
sync_progress_feed = Current page includes: { $title }
sync_progress_missing = Downloading missing unread articles: { $done }/{ $total }
sync_progress_finalizing = Updating reading state and saving synchronization checkpoint…
sync_progress_complete = Synchronization complete
sync_progress_resetting = Clearing local library…
sync_progress_duration = { $minutes }m { $seconds }s
sync_progress_eta = Elapsed { $elapsed } · About { $remaining } remaining in this stage
sync_progress_estimating = Elapsed { $elapsed } · Estimating time remaining…
sync_progress_label = Synchronization progress

reader_page_loading = Loading article…
reader_page_unavailable = This article is no longer available.
reader_page_failed = Unable to load this article. Return to the article list to try again.

settings_show_sync_status = Show synchronization status
settings_show_status_bar = Show status bar
settings_word_cloud_layout = Word cloud layout
settings_word_cloud_2d = Across and up
settings_word_cloud_1d = Across only
settings_word_cloud_font = Word cloud font
settings_word_cloud_system_font = System

# Experimental WebDAV enrollment. Private credentials are never shown in these controls.
dav_settings_title = Sync
dav_info_title = About WebDAV sync
dav_account_section = WebDAV account
dav_sync_interval = Automatic sync interval
dav_sync_interval_minutes = { NUMBER($minutes) } min
dav_description = WebDAV syncs subscriptions, collections, feed order, read status, and stars. Each device downloads articles separately and keeps its own tags. Feedbin syncs separately.

    To join an existing library, enter its ID under Advanced before connecting. Leave the ID blank to create a library.

    After changing the HTTP client, choose Save credentials.
    Use a server you trust: sync files are not encrypted on the server. To connect another device, copy the library ID from Advanced and enter it there before connecting. Changing the server requires disconnecting first.
dav_endpoint = Server URL
dav_password = Password
dav_reqwest = Alternative HTTP client
dav_manual_limited_networks = Allow limited networks
dav_manual_limited_networks_note = Applies to Sync Now and manual refreshes on cellular, hotspots, or Low Data Mode. Automatic sync waits for an unrestricted network.
dav_create = Create sync space
dav_join = Join existing space
dav_disabled = Enter your server and account details to connect.
dav_restart = Saved. Restart Fleet Reader to connect.
dav_failed = Sync failed. Your changes are saved on this device.
dav_attention = Library sync needs attention


dav_username = Username

dav_update_credentials = Save credentials


# Experimental recovery keeps the library visible without silently bypassing journaling.
dav_read_only = The library is read-only because sync could not start.
dav_credential_locked = The secure credential store is unavailable. Unlock the device and retry sync.
dav_credential_missing = The saved password is missing or unreadable. Save your password again in Sync settings.
dav_config_error = Fleet Reader could not access the saved sync configuration. Check Sync settings and restart.
dav_writes_denied = The library rejected a write. Check the log entry for opening the sync library and restart Fleet Reader.
dav_busy_error = Another session may be using the library. Close any other instance and retry.
dav_restricted = Sync is blocked on this network. Retry on unrestricted Wi-Fi.
dav_restricted_manual = Automatic sync waits for an unrestricted network. Choose Sync Now to try on this connection.
activity_failed_request = Failed operation took { NUMBER($elapsed) } ms.
dav_pause = Pause synchronization
dav_resume = Resume synchronization
dav_paused = Sync is paused. Changes are saved on this device.
dav_disconnect = Disconnect account
dav_disconnect_confirm = Back up and disconnect
dav_disconnect_message = After restart, Fleet Reader will back up this library, including unsent records, then remove its configuration and any saved sync credentials it can identify. Local feeds and articles stay. Unsent changes will not reach other devices. This does not revoke the device on the server.
dav_disconnect_restart = Restart Fleet Reader to finish backing up and disconnecting WebDAV. Your local library will be preserved.
dav_space_id = Library ID
dav_current_space = Current space
dav_copy_space = Copy library ID

dav_connect = Connect
dav_advanced = Advanced


refresh_preparing = Preparing refresh…
dav_preparing = Preparing library sync
dav_listing = Checking the server for changes
dav_folder = Preparing the sync folder
dav_membership = Checking library devices
dav_snapshots = Verifying library snapshots
dav_history = Checking library history
dav_downloading = Downloading library changes
dav_applying = Applying library changes
dav_uploading = Uploading library changes
dav_reconciling = Verifying earlier uploads
dav_publishing = Uploading snapshot parts
dav_cleanup = Removing obsolete sync files
dav_finalizing = Saving library sync results
dav_reading = Reading library data
dav_writing = Sending library data
dav_operations = { NUMBER($count) } operations
dav_short_eta = ≈ { $time }
dav_left = { NUMBER($count) } left
dav_queued = { NUMBER($count) } to upload
dav_elapsed = { $duration } elapsed
dav_eta = About { $duration } left in this step
dav_completed = { NUMBER($done) } of { NUMBER($total) } complete · { NUMBER($left) } left
dav_transferred = { NUMBER($operations) } operations · { NUMBER($sent) } B sent · { NUMBER($received) } B received
dav_next = Next automatic sync at { DATETIME($when, timeStyle: "medium") }
dav_manual_retry = Check Sync settings and retry manually
dav_pause_status = Library sync paused
dav_incomplete = Library changes still need to sync
dav_interrupted = The previous sync ended without recording a result.
dav_held = Items requiring library revision { NUMBER($revision) }: { NUMBER($count) }. Check for an app update.
dav_waiting = Changes blocked by missing earlier records: { NUMBER($count) }
dav_uploads_deferred = Remaining uploads deferred to a later sync.
dav_downloads_deferred = Remaining downloads deferred to a later sync.
dav_counts_unavailable = Could not count local changes.
dav_capacity = The library exceeded the snapshot size limit.
dav_deletions = Obsolete files awaiting cleanup: { NUMBER($count) }
dav_repaired = Restored missing library history.
dav_auth_error = Sync sign-in failed. Check your username and password.
dav_access_error = The server denied access to the sync folder.
dav_quota_error = The sync server is out of storage.
dav_rate_error = The server asked Fleet Reader to slow down.
dav_timeout_error = The sync server timed out.
dav_dns_error = Could not resolve the sync server name.
dav_tls_error = Could not establish a secure connection to the sync server.
dav_space_error = The server or library ID does not match this device.
dav_integrity_error = Some remote library data could not be verified.
dav_missing_error = The server returned incomplete library history.
dav_database_error = Could not read or save local library data.
dav_version_error = Unsupported library format. Check for an app update.
dav_connect_error = The sync server is unavailable.
dav_sync_error = Library sync failed. See Sync settings for details.
activity_warning = Warning


welcome_title = Welcome to Fleet Reader
welcome_note = Choose a feed below, enter a feed URL, or import an OPML file.
welcome_starter = Add Selected Feeds

dav_app_folder = App folder
dav_invalid_address = Enter a valid HTTPS server URL and a relative folder path. Leave the folder empty to use the server URL directly.
dav_more_info = More info
dav_diagnostic = Connection details: { $detail }

badge_setting = Show unread count on app icon
badge_include_feed = Include in app icon badge
activity_log = Activity Log
activity_clear = Clear Log
activity_clear_title = Clear the activity log?
activity_clear_message = This removes all activity entries on this device, including hidden entries. Your articles, sync settings and other devices are unaffected.
activity_clear_failed = Couldn’t clear the activity log. Try again.
activity_retention = Up to { NUMBER($days) } days · { NUMBER($feeds) } feed entries and { NUMBER($other) } other entries
activity_library_open = Opening the sync library
activity_errors = Errors only
activity_copy = Copy Contents
activity_done = Done
activity_entry_details = Entry Details
activity_no_errors = No errors recorded
activity_pair = { $first } · { $second }
activity_empty = No activity recorded
activity_load_failed = Couldn’t load the activity log.
activity_sync_transfer = { NUMBER($elapsed) } ms · Object payload: { NUMBER($sent) } B sent, { NUMBER($received) } B received
activity_sync_records = Records uploaded: { NUMBER($uploaded) } · Records downloaded: { NUMBER($downloaded) }
activity_time = { DATETIME($when, dateStyle: "medium", timeStyle: "medium") }
activity_foreground_fetch = Feed refresh
activity_background_fetch = Background feed refresh
activity_background = Background refresh
activity_background_sync = Background WebDAV sync
activity_exit_sync = WebDAV sync on leaving the app
activity_sync = WebDAV sync
activity_schedule = Background schedule
activity_started = Started
activity_completed = Completed
activity_updated = Updated
activity_unchanged = Unchanged
activity_expired = Time expired
activity_error = Failed
activity_other = Other
badge_notification_title = Unread articles
