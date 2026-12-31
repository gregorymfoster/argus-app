------------------------------ MODULE Drafts ------------------------------
(***************************************************************************)
(* Drafts: an assistant's named edits beside one Photo's saved edit, while *)
(* the person edits the same Photo in Argus.                               *)
(* Code: engine/src/library/drafts.rs and save_drafts in                   *)
(* engine/src/tools/drafts.rs. Checked with TLC by scripts/formal; skill   *)
(* .claude/skills/drafts.                                                  *)
(*                                                                         *)
(* Each action is one step in the code:                                    *)
(*   Start      draft_start: one snapshot reads the edit to begin from and *)
(*              which saved edits it may replace (bases)                   *)
(*   Save       save_draft: the row is written with those bases, after     *)
(*              slow work (Auto, a Spot's source) in between               *)
(*   Commit     commit_drafts: check, write the Version, then add it to    *)
(*              the bases of the Drafts that could be saved a moment ago,  *)
(*              in one transaction                                         *)
(*   Undo       undo_batch of the assistant's last commit                  *)
(*   Person     the person saves an edit of their own                      *)
(* Edits are numbers: 0 is the first saved edit, the person's and the      *)
(* assistant's new ones count up. Not modelled: a second Photo (a commit   *)
(* checks each one in the same transaction and stops at the first).        *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS Names, MaxEdits

VARIABLES
    saved,    \* the Photo's saved edit
    next,     \* the next new edit's number
    mine,     \* edits the person made
    draft,    \* per name: [on, edit, bases]
    work,     \* a save in progress: [on, name, bases]
    prior,    \* what the assistant's last commit replaced, or None
    seen,     \* ghost: the person's edits a Draft's author had read, per name and in work
    late,     \* ghost: a save has overlapped a commit or an undo
    lost      \* ghost: a commit replaced a person's edit its Draft never saw

vars == <<saved, next, mine, draft, work, prior, seen, late, lost>>

None == MaxEdits + 1
Off == [on |-> FALSE, edit |-> 0, bases |-> {}]
Idle == [on |-> FALSE, name |-> CHOOSE n \in Names : TRUE, bases |-> {}, seen |-> {}]

Init ==
    /\ saved = 0 /\ next = 1 /\ mine = {0}
    /\ draft = [n \in Names |-> Off]
    /\ work = Idle /\ prior = None
    /\ seen = [n \in Names |-> {}] /\ late = FALSE /\ lost = FALSE

(* from "saved", "original" or "auto": the saved edit, and what the Drafts that led to it *)
(* could replace.                                                                         *)
Led == {m \in Names : draft[m].on /\ saved \in draft[m].bases}
StartFromSaved(n) ==
    /\ ~work.on
    /\ work' = [on |-> TRUE, name |-> n,
                bases |-> {saved} \cup UNION {draft[m].bases : m \in Led},
                seen |-> ({saved} \cap mine) \cup UNION {seen[m] : m \in Led}]
    /\ UNCHANGED <<saved, next, mine, draft, prior, seen, late, lost>>

(* from another Draft, or the same one again *)
StartFromDraft(n, m) ==
    /\ ~work.on /\ draft[m].on
    /\ work' = [on |-> TRUE, name |-> n, bases |-> draft[m].bases, seen |-> seen[m]]
    /\ UNCHANGED <<saved, next, mine, draft, prior, seen, late, lost>>

Save ==
    /\ work.on /\ next < MaxEdits
    /\ draft' = [draft EXCEPT ![work.name] = [on |-> TRUE, edit |-> next, bases |-> work.bases]]
    /\ seen' = [seen EXCEPT ![work.name] = work.seen]
    /\ next' = next + 1 /\ work' = Idle
    /\ UNCHANGED <<saved, mine, prior, late, lost>>

Fresh(n) == draft[n].on /\ saved \in draft[n].bases

Commit(n) ==
    /\ Fresh(n)
    /\ lost' = (lost \/ (saved \in mine /\ saved \notin seen[n]))
    /\ prior' = saved
    /\ saved' = draft[n].edit
    /\ draft' = [m \in Names |->
                    IF Fresh(m) THEN [draft[m] EXCEPT !.bases = @ \cup {draft[n].edit}]
                    ELSE draft[m]]
    /\ late' = (late \/ work.on)
    /\ UNCHANGED <<next, mine, work, seen>>

(* undo_batch refuses when the saved edit moved on (expected revisions). *)
Undo ==
    /\ prior # None /\ saved \notin mine
    /\ saved' = prior /\ prior' = None
    /\ late' = (late \/ work.on)
    /\ UNCHANGED <<next, mine, draft, work, seen, lost>>

Person ==
    /\ next < MaxEdits
    /\ saved' = next /\ mine' = mine \cup {next} /\ next' = next + 1 /\ prior' = None
    /\ UNCHANGED <<draft, work, seen, late, lost>>

Next ==
    \/ \E n \in Names : StartFromSaved(n) \/ Commit(n)
    \/ \E n, m \in Names : StartFromDraft(n, m)
    \/ Save \/ Undo \/ Person

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK == saved \in 0..MaxEdits /\ next \in 1..MaxEdits /\ lost \in BOOLEAN

(* Saving a Draft never replaces a person's edit its author hadn't read. *)
PersonsEditKept == ~lost

(* While the person makes no new edit, the assistant can always save any of its   *)
(* Drafts, after saving or undoing another one. Once a save has overlapped a       *)
(* commit or an undo one may be refused: that is safe, and the Draft is made again. *)
SwitchingWorks == (mine = {0} /\ ~late) => \A n \in Names : draft[n].on => Fresh(n)
=============================================================================
