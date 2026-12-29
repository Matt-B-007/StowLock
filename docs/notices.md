# How StowLock tells you things

One rule for every message, so two never talk at once and each kind means
the same thing everywhere. New messages follow it; a review checks it.

| Kind | Use it for | Never |
| --- | --- | --- |
| **The page itself** (a card, a step's state, a banner) | Where something stands and what to do: "Ready to push", "Can't push yet", a failed check, the GitHub build. It stays until things change. | Repeated in another kind while you're looking at it. |
| **Pop-up** | A decision about a project you're *not* looking at: projects ready to push while you're elsewhere, a push going through, quitting with work running. | For the project already on screen on Stage: its Ready card says so. |
| **Toast** (bottom corner, a few seconds) | A quick "done" for something you just did: copied, saved, removed. | Shown while a pop-up is open: it waits, then shows when the pop-up closes. Used for anything you must act on. |
| **Desktop notification** | Something finished while StowLock isn't the window in front: checks passed or failed, a push, a GitHub build. | Shown while StowLock is in front. |

## In practice

- The checks pass for the project on screen: the **Ready to push** card
  appears at the top of Stage; the push button is at the bottom right, as
  always. No pop-up.
- The checks pass for another project, or while you're on another page or
  window: the **ready pop-up** lists it (and every other ready project).
  If StowLock isn't in front, a **desktop notification** says so too, with
  an Open button.
- You push from the card: the pop-up shows the push going through, then
  closes itself.
- Ctrl+K › Push all ready projects: the same pop-up, with every ready
  project (blocked ones listed with the reason).
- Copy for AI, Copy log and the like: a **toast**.

The code points here where it decides (`handle.rs`, the toast in
`mod.rs`, `notify` and `notify_open` in `jobs.rs`).
