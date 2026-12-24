# Background jobs: status and cancellation

Long ops (host, fetch) accept "job": true and return
{"job_id": "job-N", "op": ..., "region": ...} immediately. Poll
job_status with {"job_id": "job-N"}.

States: running -> done | error | cancelling -> cancelled.
While running/cancelling the reply carries elapsed and, for streaming
jobs, progress (phase, phase_label, done, total).

## Cancelling

cancel_job with {"job_id": "job-N"} requests cancellation and returns
{"job_id": ..., "state": "cancelling"} (or the terminal state if the
job already finished; unknown ids are an error). clear_jobs cancels
every running job and returns {"cleared": N, "cancelling": N}.

Cancellation is cooperative and real: the download/store streams poll
the cancel flag per chunk and on a 200ms timer while a chunk is
awaited, and it is checked again before import and catalog writes. A
cancelled job therefore:

- stops transferring promptly, even against a stalled server;
- deletes its partial cache file;
- never imports, catalogs, or falls back to another source
  (a cancelled storage fetch does not fall back to Geofabrik or to the
  public storage node);
- ends in terminal state cancelled with error "cancelled by user".

The one-long-job slot frees only when the worker has actually stopped
(state cancelled), never while it is still cancelling, so a new
host/fetch can never write the same cache file concurrently with a
dying download. Starting one in between is refused with the usual
"a long job is already running" error.

## Pinned storage endpoint

An explicit storage_url in open (advanced settings) is pinned: reads
use only that endpoint and never silently fall back to
public_storage_url. Clearing storage_url (or setting the standard
local URL) restores auto-detection: local node, else public fallback.
