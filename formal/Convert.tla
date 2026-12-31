------------------------------ MODULE Convert ------------------------------
(***************************************************************************)
(* Convert: Photos edited on the old rendering move to today's in the      *)
(* background, one by one, while the person edits, undoes and puts old     *)
(* Versions back, and two processes (the app and `argus work`) may both be *)
(* at it. Code: engine/src/library/convert.rs and `one` in                 *)
(* engine/src/convert.rs. Checked with TLC by scripts/formal; skill        *)
(* .claude/skills/convert-edits.                                           *)
(*                                                                         *)
(* Each action is one step in the code:                                    *)
(*   Take       to_convert, then versions().pop(): the newest Version of a *)
(*              Photo that waits, with its number                          *)
(*   Save       save_converted: one statement adds the Version after the   *)
(*              one that was read, if none is newer                        *)
(*   Kill       the process quits: the work on that Photo is lost          *)
(*   Edit       the person saves an edit on top of the newest Version. It  *)
(*              keeps that Version's rendering                             *)
(*   PutBack    an old Version from History, or an Undo: a new Version     *)
(*              with an earlier one's Recipe, its mark too                 *)
(*   Open       another Photo is on screen                                 *)
(* A Photo is its Versions, oldest first: "old" (marked, made for the old  *)
(* rendering), "today" (made on today's by the person) or "moved" (made by *)
(* this job). Not modelled: a Photo whose original is away (it waits, as   *)
(* the one on screen does) and Looks (read with the Version).              *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANTS Photos, Workers, MaxVersions

VARIABLES
    versions, \* per Photo: its Versions, oldest first
    open,     \* the Photo on screen
    work,     \* per process: the Photo and Version it is working from, or Idle
    lost,     \* ghost: a move replaced a Version it never read
    twice     \* ghost: a move started from one that was on today's rendering

vars == <<versions, open, work, lost, twice>>

Idle == [photo |-> CHOOSE p \in Photos : TRUE, from |-> 0]
Newest(p) == Len(versions[p])
Old(p) == versions[p][Newest(p)] = "old"
Add(p, v) == versions' = [versions EXCEPT ![p] = Append(@, v)]

Init ==
    /\ versions = [p \in Photos |-> <<"old">>]
    /\ open \in Photos
    /\ work = [w \in Workers |-> Idle]
    /\ lost = FALSE /\ twice = FALSE

Take(w, p) ==
    /\ work[w].from = 0
    /\ Old(p) /\ open # p
    /\ work' = [work EXCEPT ![w] = [photo |-> p, from |-> Newest(p)]]
    /\ UNCHANGED <<versions, open, lost, twice>>

Save(w) ==
    LET p == work[w].photo
        read == work[w].from
    IN /\ read # 0
       /\ IF Newest(p) = read
          THEN /\ Add(p, "moved")
               /\ lost' = (lost \/ Newest(p) # read)
               /\ twice' = (twice \/ ~Old(p))
          ELSE UNCHANGED <<versions, lost, twice>>
       /\ work' = [work EXCEPT ![w] = Idle]
       /\ UNCHANGED open

Kill(w) ==
    /\ work[w].from # 0
    /\ work' = [work EXCEPT ![w] = Idle]
    /\ UNCHANGED <<versions, open, lost, twice>>

Edit(p) ==
    /\ Newest(p) < MaxVersions
    /\ Add(p, IF Old(p) THEN "old" ELSE "today")
    /\ UNCHANGED <<open, work, lost, twice>>

PutBack(p) ==
    /\ Newest(p) < MaxVersions
    /\ \E v \in 1..Newest(p) : Add(p, versions[p][v])
    /\ UNCHANGED <<open, work, lost, twice>>

Open(p) ==
    /\ open # p /\ open' = p
    /\ UNCHANGED <<versions, work, lost, twice>>

Next ==
    \/ \E w \in Workers, p \in Photos : Take(w, p)
    \/ \E w \in Workers : Save(w) \/ Kill(w)
    \/ \E p \in Photos : Edit(p) \/ PutBack(p) \/ Open(p)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ \A p \in Photos : versions[p] \in Seq({"old", "today", "moved"})
    /\ open \in Photos

(* A Photo edited while its new Version was worked out keeps that edit. *)
PersonsEditKept == ~lost

(* A Photo already on today's rendering is never moved again. *)
MovedOnce == ~twice

(* A Photo left on the old rendering, and not on screen, can always be taken by a *)
(* process with nothing to do.                                                    *)
NoneLeftBehind ==
    \A w \in Workers, p \in Photos :
        (work[w].from = 0 /\ Old(p) /\ open # p) => ENABLED Take(w, p)
=============================================================================
