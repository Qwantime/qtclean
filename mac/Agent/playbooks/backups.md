# Backups that are no longer needed

A backup is removed on evidence, never on its name or age alone.

1. Call `survey` and read the `backups` group, then `contents` with the place of each row you
   need: it lists what a folder of copies holds, with sizes and dates. `inspect` takes only the
   ids of findings from the brief that opened the dialog, not the ids of survey rows; use it for
   such a finding when you need its evidence (it tells which files are identical by SHA-256).
2. Sort what you see into: a series of dated copies of one thing (dumps of one database, archives
   of one site); identical files; single copies of something. A single copy stays.
3. In a series the newest complete copy stays. "Complete" is checked, not assumed: an archive
   lists (`gzip -t`, `tar -tf`, `unzip -t`), a custom-format PostgreSQL dump lists with
   `pg_restore -l`, a plain SQL dump ends with its completion comment, an SQLite file passes
   `PRAGMA integrity_check`. Say which check you ran and its result. If the newest copy fails,
   stop and tell the owner: then the older ones are the backup.
4. Propose: the identical files (naming the file that stays) and the older members of a checked
   series (naming the copy that stays and the check it passed). Each with its size.
5. These rows are `locked`. Take them with `trim` only after the owner agreed to exactly that
   list: pass it in `cut` and in `unlock`; the confirmation in QtClean lifts the locks. With the
   archive set up, offer `snapshot: true` and say that it saves the whole project first.
6. Report from the receipt, and say what remains as the backup of each thing.
