# Keep only the code

The owner wants the folder to hold what Git tracks, the new files that are not ignored, and the
settings and keys outside Git. Everything else goes: builds and dependencies, clean merged
checkouts, local materials, leftovers outside the folder, and the backups the owner names.

1. Call `survey` with `tails: true`: the `code` preset takes the leftovers outside the folder
   too. Read `git` first. If there is work that is not committed, not pushed or stashed, say so
   before anything else: the code stays on disk, but the owner should know that a server does
   not have it.
2. The `code` preset takes only rows that are `free`. Rows of `backups` and `local` that are
   `locked` hold the only copy of something (data, settings or keys inside, a repository
   inside): list them with their sizes and reasons and ask which of them go too. Pass exactly
   the ones the owner named in `cut` and in `unlock`, never others. If the archive is set up,
   the plan can save the project there first: say whether you ask for that (`snapshot: true`)
   and why. Without an archive the rows go to the Trash and can be put back until it is
   emptied.
3. Session logs of agents and `locked` checkouts are not part of this command. Say that they
   stay, and that the logs are the raw material of the project's record.
4. Call `trim` with `preset: "code"`, `cut` and `unlock` with the rows the owner named,
   `snapshot` as decided, and `apply: true`. A plan that unlocks rows or takes a snapshot is
   confirmed by the owner in person; any other runs with the access the owner gave.
5. Report from the receipt: what went, where the snapshot is if one was taken, what stayed and
   why, and the size of the folder now.
