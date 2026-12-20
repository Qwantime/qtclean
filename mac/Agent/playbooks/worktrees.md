# Remove the linked checkouts, keep the primary one

1. Call `survey` and read the `worktrees` group.
2. For each checkout say in one line what it is: its branch, when it last changed, and its state.
   - `free`: clean and merged. Git removes it, nothing is lost.
   - `locked`: it has unsaved or unmerged work. List what (the reason names it). If the owner
     decides to remove it, its folder goes to the Trash and its branch stays in the repository.
   - `held`: say what holds it (a running process, Git's own lock) and what would lift it.
3. Take the `free` ones with `trim` at once. Take a `locked` one only on the owner's word for that
   checkout: name each by its folder in your question, and pass exactly those ids in `cut` and
   in `unlock`.
4. Report from the receipt. For a checkout that went to the Trash say how to bring it back: put
   the folder back from the Trash and run `git worktree repair` in the primary checkout.

Never remove a checkout with `rm` or `git worktree remove --force`.
