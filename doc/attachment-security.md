# Opening and saving email attachments safely

Recommendations for Wavelope, December 20, 2026. The quarantine mark is built (`core/src/quarantine.rs`, 2026-12-22): every attachment downloaded and every copy saved has it. The scan and the rules about what may open are proposed.

Keep attachments on demand. A double-click on an ordinary PDF should download it, scan it and open it without another Wavelope confirmation. Apply the same checks to every sender, including approved contacts. Someone who trusts a sender to show pictures hasn't agreed to run code from them.

## What Wavelope should allow

| Result | Open in Wavelope or another app | Save to Downloads |
| --- | --- | --- |
| Ordinary document or image, scan complete with no detection | Allow | Allow |
| Executable, script or installer, scan complete with no detection | Refuse direct launch and offer to save | Allow with macOS quarantine |
| Malware detected | Block and discard the download | Block |
| Unable to verify | Explain why and offer to retry | Block until verified |

Check the filename, declared MIME type and actual contents together. A document icon or a name like `Invoice.pdf.app` can mislead someone who intended to open an invoice. If the file might run code, keep it out of the direct-open path even when the scanner reports no detection. Let the user handle it deliberately in Finder.

For Save all, save the files that pass and list each skipped file with its reason. Distinguish a detection from an incomplete scan. An unavailable scanner, stale definitions, a timeout, a scan limit or an encrypted archive whose contents can't be inspected should never silently count as a successful scan.

## Where to scan

[The download worker](../src/downloads.rs) already receives the JMAP attachment as bytes in memory. Scan those bytes in the background before calling [`Store::save_download`](../core/src/store/cache.rs). The private attachment cache is the first file Wavelope writes, even when the user only wants to open the attachment. Write exactly the bytes that passed.

Cover single saves, Save all, double-clicks and inline attachments in both the [message view](../src/email_view.rs) and [original HTML view](../src/original.rs). Keep the existing remote-content checks. Verify previously cached files before reuse if they lack a scan result, have changed or need a fresh scan. A cache hit currently bypasses the download worker.

Start with a local ClamAV daemon over a Unix socket using [INSTREAM](https://docs.clamav.net/manual/Usage/ClamdProtocol.html). Keep private attachments on the Mac. Use [FreshClam](https://docs.clamav.net/manual/Usage/SignatureManagement.html) to update definitions automatically and check that the running daemon has loaded them. ClamAV [usually publishes updates once or twice a day](https://docs.clamav.net/faq/faq-cvd.html). Keep the engine patched separately. A current database can still miss a new threat.

**Disk writes matter.** ClamAV's daemon [creates a temporary file](https://github.com/Cisco-Talos/clamav/blob/main/clamd/session.c#L613) and [writes the stream to it](https://github.com/Cisco-Talos/clamav/blob/main/clamd/server-th.c#L835). This design prevents Wavelope from caching or exporting an unverified download. If even scanner temporary files are unacceptable, first evaluate an isolated helper using [ClamAV's memory-buffer API](https://github.com/Cisco-Talos/clamav/blob/main/libclamav/clamav.h) and verify temporary storage behavior during archive extraction and document parsing.

## Why keep macOS quarantine

Mark every downloaded attachment with macOS quarantine before handing it to another app. Verify that copies in Downloads retain the mark. It preserves the file's external origin when someone opens it later in Finder.

For downloaded software, [Gatekeeper](https://support.apple.com/guide/security/gatekeeper-and-runtime-protection-sec5599b66df/web) checks signing, notarization and integrity. A first launch can prompt for approval, but macOS can also [block software or move known malware to the Trash](https://support.apple.com/en-us/102445). An ordinary PDF generally opens without a software-launch prompt. Quarantine offers little assurance against a PDF that exploits a bug in its reader, so keep the content scan too.

## How to verify

- Open a clean PDF and save a copy. Check quarantine on both the cache file and the exported copy, and verify that Wavelope adds no confirmation.
- Try a harmless script disguised as a document. Verify that a clean scan still cannot trigger direct execution.
- Simulate detections, timeouts, an offline scanner, stale definitions and incomplete archive scans. Verify that no new blocked file reaches the cache, Downloads or a renderer.
- Exercise a mixed Save all, a previously cached file and inline images in both views. Confirm that each path respects the same verdict.
