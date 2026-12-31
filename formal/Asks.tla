------------------------------- MODULE Asks -------------------------------
(***************************************************************************)
(* Asks: an AI app puts edits in front of the person and reads the answer, *)
(* while its Drafts keep changing and the person takes their time.         *)
(* Code: engine/src/library/briefs.rs, engine/src/tools/briefs.rs and the  *)
(* window's screens/Ask.tsx. Checked with TLC by scripts/formal; skill     *)
(* .claude/skills/briefs.                                                  *)
(*                                                                         *)
(* Each action is one step in the code:                                    *)
(*   Refine     save_draft: the Drafts an Ask was made from move on        *)
(*   Put        ask_person: withdraw the open Ask, write the new one with  *)
(*              the Recipes as they are, in one transaction                *)
(*   Look       the window polls and draws the open Ask                    *)
(*   Answer     answer_ask, for the Ask on screen: one UPDATE that only    *)
(*              matches an Ask still waiting                               *)
(*   Read       read_answer                                                *)
(*   Hand       hand_to_ai: a new Brief ends the old one and what it asked *)
(* Not modelled: note and fixes, which travel with the choice.             *)
(***************************************************************************)
EXTENDS Naturals, FiniteSets

CONSTANTS MaxAsks, MaxEdits

VARIABLES
    edit,     \* the Drafts, as one number that goes up
    asks,     \* per Ask: [state, shown]; shown is the edit it holds
    count,    \* Asks written so far
    screen,   \* the Ask drawn in the window, and what it shows: [ask, edit]
    meant,    \* ghost: per Ask, the edit the person was looking at when they answered (0: they haven't)
    read      \* ghost: Asks whose answer the AI app has read, with what it took it to mean

vars == <<edit, asks, count, screen, meant, read>>

Ids == 1..MaxAsks
Blank == [ask |-> 0, edit |-> 0]

Init ==
    /\ edit = 1 /\ count = 0 /\ screen = Blank /\ read = {}
    /\ asks = [i \in Ids |-> [state |-> "none", shown |-> 0]]
    /\ meant = [i \in Ids |-> 0]

Refine == edit < MaxEdits /\ edit' = edit + 1 /\ UNCHANGED <<asks, count, screen, meant, read>>

Withdrawn == [i \in Ids |-> IF asks[i].state = "open" THEN [asks[i] EXCEPT !.state = "withdrawn"] ELSE asks[i]]

Put ==
    /\ count < MaxAsks
    /\ count' = count + 1
    /\ asks' = [Withdrawn EXCEPT ![count + 1] = [state |-> "open", shown |-> edit]]
    /\ UNCHANGED <<edit, screen, meant, read>>

Hand == asks' = Withdrawn /\ UNCHANGED <<edit, count, screen, meant, read>>

Look ==
    /\ LET waiting == {i \in Ids : asks[i].state = "open"} IN
       screen' = IF waiting = {} THEN Blank
                 ELSE LET i == CHOOSE x \in waiting : TRUE IN [ask |-> i, edit |-> asks[i].shown]
    /\ UNCHANGED <<edit, asks, count, meant, read>>

(* An answer to an Ask that moved on is refused, and the window draws again. *)
Answer ==
    /\ screen.ask # 0
    /\ IF asks[screen.ask].state = "open"
       THEN /\ asks' = [asks EXCEPT ![screen.ask].state = "answered"]
            /\ meant' = [meant EXCEPT ![screen.ask] = screen.edit]
       ELSE UNCHANGED <<asks, meant>>
    /\ screen' = Blank
    /\ UNCHANGED <<edit, count, read>>

Read(i) ==
    /\ asks[i].state = "answered"
    /\ read' = read \cup {[ask |-> i, edit |-> asks[i].shown]}
    /\ UNCHANGED <<edit, asks, count, screen, meant>>

Next == Refine \/ Put \/ Hand \/ Look \/ Answer \/ \E i \in Ids : Read(i)

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
TypeOK ==
    /\ edit \in 1..MaxEdits /\ count \in 0..MaxAsks
    /\ \A i \in Ids : asks[i].state \in {"none", "open", "answered", "withdrawn"}

(* The person has one question at a time. *)
OneOpen == Cardinality({i \in Ids : asks[i].state = "open"}) <= 1

(* What the AI app takes an answer to be about is what the person was looking at. *)
AnswerIsAboutWhatWasShown == \A r \in read : r.edit = meant[r.ask]

(* An answer stands: nothing that comes later changes or withdraws it. *)
AnswersStand == \A i \in Ids : meant[i] # 0 => asks[i].state = "answered"
=============================================================================
