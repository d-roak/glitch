; Single-client projection of glitch-journal's atomic record and transition operations.
(set-logic QF_DT)

(declare-datatypes ((JournalState 0))
  (((Missing) (Pending) (Accepted) (Rejected) (Unknown) (Open)
    (Filled) (Canceled) (VenueRejected))))

(define-fun terminal ((state JournalState)) Bool
  (or (= state Rejected) (= state Filled) (= state Canceled) (= state VenueRejected)))

(define-fun reconciled ((state JournalState)) Bool
  (or (= state Open) (= state Filled) (= state Canceled) (= state VenueRejected)))

(define-fun permits ((previous JournalState) (next JournalState)) Bool
  (or (and (= previous Pending)
           (or (= next Accepted) (= next Rejected) (= next Unknown) (reconciled next)))
      (and (or (= previous Accepted) (= previous Open))
           (or (= next Unknown) (reconciled next)))
      (and (= previous Unknown) (reconciled next))))

(declare-const previous JournalState)
(declare-const requested JournalState)
(declare-const record Bool)
(declare-const halted Bool)
(declare-const another-unresolved Bool)
(declare-const completed-commit Bool)
(declare-const previously-issued Bool)

(define-fun permit-issued () Bool
  (and record (not halted) (not another-unresolved) (= previous Missing) completed-commit))

(define-fun advance () Bool
  (and (not record) (not halted) (permits previous requested) completed-commit))

(define-fun next () JournalState
  (ite permit-issued Pending (ite advance requested previous)))

(define-fun issued () Bool
  (or previously-issued permit-issued))

(echo "Halted record and transition cannot modify the client's state. Expected sat then unsat.")
(push)
(assert halted)
(check-sat)
(assert (or advance (distinct next previous) permit-issued))
(check-sat)
(pop)

(echo "Terminal histories are absorbing. Expected sat then unsat.")
(push)
(assert (terminal previous))
(check-sat)
(assert (or advance (distinct next previous) permit-issued))
(check-sat)
(pop)

(echo "Only a completed admission produces the first pending event. Expected sat then unsat.")
(push)
(assert (= next Pending))
(assert (= previous Missing))
(check-sat)
(assert (not (and completed-commit permit-issued)))
(check-sat)
(pop)

(echo "A rejected or failed operation does not append an event. Expected sat then unsat.")
(push)
(assert (not completed-commit))
(check-sat)
(assert (or advance (distinct next previous) permit-issued))
(check-sat)
(pop)

(echo "A persisted client ID cannot receive a second permit. Expected sat then unsat.")
(push)
(assert (= previously-issued (distinct previous Missing)))
(assert previously-issued)
(check-sat)
(assert permit-issued)
(check-sat)
(pop)

(echo "Issued identity remains persisted after every modeled operation. Expected sat then unsat.")
(push)
(assert (= previously-issued (distinct previous Missing)))
(check-sat)
(assert (distinct issued (distinct next Missing)))
(check-sat)
(pop)
