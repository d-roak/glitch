; Decimal arithmetic modeled as exact rational values or integer fee quanta.
(set-logic QF_NIRA)

(declare-const price Real)
(define-fun factor () Real (* price (- 1.0 price)))

(echo "Interior prices have a shape factor at most one quarter. Expected sat then unsat.")
(push)
(assert (and (< 0.0 price) (< price 1.0)))
(check-sat)
(assert (or (< factor 0.0) (> factor (/ 1.0 4.0))))
(check-sat)
(pop)

(echo "The shape-factor bound holds for every supported exponent. Expected sat then unsat.")
(push)
(declare-const f Real)
(assert (and (<= 0.0 f) (<= f (/ 1.0 4.0))))
(check-sat)
(assert (or (> (* f f) (/ 1.0 16.0))
            (> (* f f f) (/ 1.0 64.0))
            (> (* f f f f) (/ 1.0 256.0))))
(check-sat)
(pop)

; At price .50 and fee rate .07, each one hundredth of a share has an
; unrounded fee of 35/2 quanta. fee_for rounds each computed fee up.
(define-fun rounded-quanta ((hundredths Int)) Int
  (div (+ (* 35 hundredths) 1) 2))

(echo "Independent fragment rounding can exceed the reserve. Expected sat with 1752 against 1751.")
(define-fun fragment-quanta () Int
  (+ (rounded-quanta 1) (rounded-quanta 1) (rounded-quanta 1) (rounded-quanta 97)))
(define-fun reserved-quanta () Int (+ (rounded-quanta 100) 1))
(assert (> fragment-quanta reserved-quanta))
(check-sat)
(get-value (fragment-quanta reserved-quanta))
