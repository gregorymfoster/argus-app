--------------------------- MODULE CloudOriginals ---------------------------
(***************************************************************************)
(* Cloud originals (ADR 0022): one Photo's original freed from the Mac to  *)
(* its Google Drive place and downloaded back, with two downloaders        *)
(* (the app's Queue and `argus work`), either killed at any step.          *)
(* Code: engine/src/library/places/cloud.rs. Checked with TLC by           *)
(* scripts/formal; skill .claude/skills/cloud-originals.                   *)
(*                                                                         *)
(* Each action is one step in the code:                                    *)
(*   FStart    free_up_space: a row and no file is "already"; no file is   *)
(*             skipped; else on to Drive                                   *)
(*   FCheck    drive.file(id): Drive's size, MD5 and bin state, now        *)
(*   FLock     hold (an OS file lock the kernel drops on a kill)           *)
(*   FRecheck  under the lock: the file is still here                      *)
(*   FRow      INSERT .. ON CONFLICT DO UPDATE cloud_originals             *)
(*   FUnlink   remove_file, then the lock goes                             *)
(*   DStart    download_originals: no row is "already"; row and file       *)
(*             ("both") forgets the row under the lock; else download      *)
(*   DWrite    each transfer owns a fresh file, initially incomplete      *)
(*   DFetch    download_to the hidden .argus-download, hashed; a copy that *)
(*             isn't the Photo's blake3 is removed and nothing changes     *)
(*   DLock     hold                                                        *)
(*   DPlace    rename into place (or drop the part if a file is there)     *)
(*   DForget   DELETE the row, then the lock goes                          *)
(*   Crash     a process dies mid-step; its lock goes with it              *)
(*   Bin       the person bins or replaces the copy in Drive, any time     *)
(* Not modelled: a second Photo (Photos never share a row or a file).      *)
(***************************************************************************)
EXTENDS Naturals

CONSTANTS MaxRuns, MaxCrashes

Readers == {"down", "other"}
Procs == {"free"} \cup Readers
Slot(p) == p

VARIABLES
    file,      \* the original's file is on this Mac
    good,      \* ...and it is the Photo's own bytes (blake3)
    row,       \* a cloud_originals row is saved
    drive,     \* the copy in Drive: "good", "changed" (other bytes) or "binned"
    part,      \* the hidden .argus-download: "none", "good" (the Photo's bytes) or "bad"
    lock,      \* who holds the Library's lock: "none" or a process
    pc, runs, crashes,
    seen,      \* free: what Drive said at FCheck (ghost)
    freedBlind \* a file was removed without a fresh good answer from Drive (ghost)

vars == <<file, good, row, drive, part, lock, pc, runs, crashes, seen, freedBlind>>

Init ==
    /\ file = TRUE /\ good = TRUE /\ row = FALSE /\ drive = "good" /\ part = [p \in Readers |-> "none"]
    /\ lock = "none"
    /\ pc = [p \in Procs |-> "idle"]
    /\ runs = [p \in Procs |-> 0] /\ crashes = 0
    /\ seen = "none" /\ freedBlind = FALSE

Go(p, to) == pc' = [pc EXCEPT ![p] = to]
Begin(p) == /\ pc[p] = "idle" /\ runs[p] < MaxRuns
            /\ runs' = [runs EXCEPT ![p] = @ + 1]

(* ---- Free ---- *)
FStart ==
    /\ Begin("free")
    /\ IF row /\ ~file THEN Go("free", "idle")
       ELSE IF ~file THEN Go("free", "idle")
       ELSE Go("free", "check")
    /\ UNCHANGED <<file, good, row, drive, part, lock, crashes, seen, freedBlind>>

FCheck ==
    /\ pc["free"] = "check"
    /\ seen' = drive
    /\ IF drive = "good" THEN Go("free", "lock") ELSE Go("free", "idle")
    /\ UNCHANGED <<file, good, row, drive, part, lock, runs, crashes, freedBlind>>

FLock ==
    /\ pc["free"] = "lock" /\ lock = "none"
    /\ lock' = "free" /\ Go("free", "recheck")
    /\ UNCHANGED <<file, good, row, drive, part, runs, crashes, seen, freedBlind>>

FRecheck ==
    /\ pc["free"] = "recheck"
    /\ IF file THEN Go("free", "row") /\ lock' = lock
       ELSE Go("free", "idle") /\ lock' = "none"
    /\ UNCHANGED <<file, good, row, drive, part, runs, crashes, seen, freedBlind>>

FRow ==
    /\ pc["free"] = "row"
    /\ row' = TRUE /\ Go("free", "unlink")
    /\ UNCHANGED <<file, good, drive, part, lock, runs, crashes, seen, freedBlind>>

FUnlink ==
    /\ pc["free"] = "unlink"
    /\ file' = FALSE
    /\ freedBlind' = (freedBlind \/ seen # "good")
    /\ lock' = "none" /\ Go("free", "idle")
    /\ UNCHANGED <<good, row, drive, part, runs, crashes, seen>>

(* ---- Download ---- *)
DStart(p) ==
    /\ Begin(p)
    /\ IF ~row THEN Go(p, "idle")
       ELSE IF file THEN Go(p, "lockboth")
       ELSE Go(p, "write")
    /\ UNCHANGED <<file, good, row, drive, part, lock, crashes, seen, freedBlind>>

DLockBoth(p) ==
    /\ pc[p] = "lockboth" /\ lock = "none"
    /\ lock' = p /\ Go(p, "both")
    /\ UNCHANGED <<file, good, row, drive, part, runs, crashes, seen, freedBlind>>

DBoth(p) ==
    /\ pc[p] = "both"
    /\ row' = IF file THEN FALSE ELSE row
    /\ lock' = "none" /\ Go(p, "idle")
    /\ UNCHANGED <<file, good, drive, part, runs, crashes, seen, freedBlind>>

DWrite(p) ==
    /\ pc[p] = "write"
    /\ Go(p, "fetch") /\ part' = [part EXCEPT ![Slot(p)] = "bad"]
    /\ UNCHANGED <<file, good, row, drive, lock, runs, crashes, seen, freedBlind>>

DFetch(p) ==
    /\ pc[p] = "fetch"
    /\ IF drive = "binned" THEN part' = [part EXCEPT ![Slot(p)] = "none"] /\ Go(p, "idle")
       ELSE IF drive = "changed" THEN part' = [part EXCEPT ![Slot(p)] = "none"] /\ Go(p, "idle")  \* blake3 differs: removed
       ELSE part' = [part EXCEPT ![Slot(p)] = "good"] /\ Go(p, "lock")
    /\ UNCHANGED <<file, good, row, drive, lock, runs, crashes, seen, freedBlind>>

DLock(p) ==
    /\ pc[p] = "lock" /\ lock = "none"
    /\ lock' = p /\ Go(p, "place")
    /\ UNCHANGED <<file, good, row, drive, part, runs, crashes, seen, freedBlind>>

DPlace(p) ==
    /\ pc[p] = "place"
    /\ IF file THEN UNCHANGED <<file, good>>
       ELSE file' = TRUE /\ good' = (part[Slot(p)] = "good")
    /\ part' = [part EXCEPT ![Slot(p)] = "none"] /\ Go(p, "forget")
    /\ UNCHANGED <<row, drive, lock, runs, crashes, seen, freedBlind>>

DForget(p) ==
    /\ pc[p] = "forget"
    /\ row' = FALSE /\ lock' = "none" /\ Go(p, "idle")
    /\ UNCHANGED <<file, good, drive, part, runs, crashes, seen, freedBlind>>

(* ---- The world ---- *)
Crash ==
    /\ crashes < MaxCrashes
    /\ \E p \in Procs :
        /\ pc[p] # "idle"
        /\ Go(p, "idle")
        /\ lock' = IF lock = p THEN "none" ELSE lock
    /\ crashes' = crashes + 1
    /\ UNCHANGED <<file, good, row, drive, part, runs, seen, freedBlind>>

Bin ==
    /\ drive = "good"
    /\ \E d \in {"changed", "binned"} : drive' = d
    /\ UNCHANGED <<file, good, row, part, lock, pc, runs, crashes, seen, freedBlind>>

Next == FStart \/ FCheck \/ FLock \/ FRecheck \/ FRow \/ FUnlink
     \/ (\E p \in Readers : DStart(p) \/ DLockBoth(p) \/ DBoth(p) \/ DWrite(p) \/ DFetch(p) \/ DLock(p) \/ DPlace(p) \/ DForget(p))
     \/ Crash \/ Bin

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK == /\ part \in [Readers -> {"none", "good", "bad"}]
          /\ drive \in {"good", "changed", "binned"}
          /\ lock \in {"none"} \cup Procs

(* An original not on the Mac always has its row, so Argus knows Drive has it. *)
Tracked == ~file => row

(* A file is removed only after Drive said, just before, that its copy is good. *)
FreedOnlyWhenChecked == ~freedBlind

(* A file Argus puts back is the Photo's own bytes. *)
PutBackIsTheOriginal == file => good
=============================================================================
