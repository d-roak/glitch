; Models QuoteTime::check in glitch-polymarket and the frozen reduce-only guard.
(set-logic QF_LIRA)

(declare-const now Int)
(declare-const timestamp Int)
(declare-const max-age Int)
(define-fun u64 ((value Int)) Bool (and (<= 0 value) (<= value 18446744073709551615)))
(assert (and (u64 now) (u64 timestamp) (u64 max-age)))
(define-fun allowed-config () Bool (and (<= now 9007199254740992) (<= max-age 2000)))
; u64::checked_sub can only fail below zero when both operands are u64.
(define-fun age () Int (- now timestamp))
(define-fun fresh () Bool (and allowed-config (u64 age) (<= age max-age)))

(echo "A future timestamp cannot pass freshness. Expected sat then unsat.")
(push)
(assert (> timestamp now))
(check-sat)
(assert fresh)
(check-sat)
(pop)

(echo "The exact maximum age passes an allowed configuration. Expected sat then unsat.")
(push)
(assert (and allowed-config (= age max-age)))
(check-sat)
(assert (not fresh))
(check-sat)
(pop)

(declare-const position Real)
(declare-const signed-order Real)
(define-fun magnitude ((value Real)) Real (ite (< value 0) (- value) value))
; Exact-arithmetic form of position != 0 and signed-order * position < 0.
(define-fun opposite () Bool
  (or (and (> position 0) (< signed-order 0))
      (and (< position 0) (> signed-order 0))))
(define-fun after-fill () Real (+ position signed-order))
(define-fun allowed-reduce () Bool
  (and opposite (<= (magnitude signed-order) (magnitude position))))

(echo "One reduce-only fill strictly reduces absolute exposure and cannot flip its sign. Expected sat then unsat.")
(push)
(assert allowed-reduce)
(check-sat)
(assert (or (>= (magnitude after-fill) (magnitude position))
            (and (> position 0) (< after-fill 0))
            (and (< position 0) (> after-fill 0))))
(check-sat)
(pop)
