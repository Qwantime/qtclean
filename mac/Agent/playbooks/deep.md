# A deeper pass over the project

The quick look has already answered from the survey. You are called for what it could not
settle: rows it left for the owner's eyes, and groups where names and sizes were not enough.

1. Call `survey`. If the owner's message names rows or a group, work on exactly those. Otherwise
   take `local`, `backups` and `locked` checkouts, the largest first.
2. For each undecided row find out what it is, with the cheapest tool that answers: `contents`
   for what a folder holds, `find` for what is large or old inside it, reading a few files for
   what the data is, `git` for whether the repository refers to it (a script that writes it, a
   path in a config, an entry in `.gitignore`), `docker` and `holders` for who uses it.
3. Decide for each: it can be made again (say by what), it is a copy of something that stays
   (name it), it is the only copy of something (it stays), or you could not tell (say what would
   tell).
4. Send your decisions to the board with `propose`: the row ids to cut with a reason each, and
   the rows to leave with a reason each. The owner sees them as ticks and decides there. Do not
   call `trim` in this command.
5. In the chat, give the conclusion first and then the three findings that change the most.

Stay inside the project's folder and the places the tools name.
