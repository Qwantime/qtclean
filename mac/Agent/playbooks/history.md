# The Git history

Two different things. Keep them apart in everything you say.

**Pack the store** (`git-compact`) loses nothing that a branch, a tag or the stash reaches. What
was dropped more than a week ago (amended or reset commits) goes. It takes from seconds to
minutes. Propose it freely, carry it out with `trim`.

**Keep only the latest snapshot** (`git-shallow`) cuts the local history down to the tips of the
branches. The commit ids do not change and the working tree is untouched, but `git log` shows one
commit and `git blame` knows nothing older. It is allowed only when the history exists elsewhere:

- everything is on the server: the engine checks that with the server itself, and the history
  comes back with one command (`git fetch --unshallow`, or «Вернуть историю» in QtClean);
- or the whole history is first saved into QtClean's archive as one file, proven by reading it
  back, and comes back from there.

1. Call `survey`, read `git` and the two rows of `history` with their reasons.
2. Say how large the store is and what each of the two would do here, in the owner's terms. If
   the engine refuses the second one, give its reason and what lifts it (push the branches, set
   up the archive, apply or drop a stash).
3. Carry out only what the owner asked for, with `trim`. `git-shallow` is always the owner's
   explicit choice: never include it because it "saves more". When the owner asks for it, pass
   its id in `cut` and in `unlock`; the plan then asks the server or the archive once more.
4. Report the size before and after from the receipt, and for a cut history where it can be
   brought back from.

Never run `git gc`, `git reflog expire`, `git filter-repo` or a rebase yourself, and never write
into `.git`.
