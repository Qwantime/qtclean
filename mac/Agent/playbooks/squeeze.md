# Squeeze the project

The owner keeps the project and wants it as small as it can be without losing anything.

1. Call `survey`. Its `squeeze` preset is exactly what a build or an install restores, the clean
   merged checkouts, and packing the Git store.
2. Say in two or three sentences what goes and how much it frees, and what you leave alone and
   why (anything `locked` or `held` is not part of a squeeze). If something restorable changed
   within the last day, say that the next build will take longer.
3. Call `trim` with `preset: "squeeze"` and `apply: true`. The plan is carried out with the
   access the owner gave: under a standing permission it runs without another question, so what
   you said in step 2 must come before this call.
4. Read the receipt. Report what went, what was freed as measured, what stayed and the engine's
   reason for each. If the run stopped, say where and why.

Do not add rows to a squeeze on your own judgement. If you see something else worth removing,
name it after the report as a separate suggestion with its reason.
