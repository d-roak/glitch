use bigdecimal::{BigDecimal, Context as BigContext, RoundingMode as BigRound};
use dec::{Context, Decimal, Rounding, Status};
use fastnum::{
    decimal::{Context as FastContext, RoundingMode as FastRound, SignalsTraps},
    D128, D256,
};
use rust_decimal::{Decimal as Small, MathematicalOps, RoundingStrategy};
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::io::{self, BufRead};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

struct Allocator;

// All allocation requests go to System. Count Rust allocations and reallocations.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Relaxed);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Allocator = Allocator;

type Wide = Decimal<32>;

#[derive(Debug)]
struct Vector<'a> {
    precision: usize,
    op: &'a str,
    left: &'a str,
    right: &'a str,
    expected: &'a str,
}

fn wide_context(precision: usize, rounding: Rounding) -> Context<Wide> {
    let mut ctx = Context::default();
    ctx.set_precision(precision).unwrap();
    ctx.set_max_exponent(999_999).unwrap();
    ctx.set_min_exponent(-999_999).unwrap();
    ctx.set_rounding(rounding);
    ctx
}

fn dec_number(v: &Vector<'_>) -> Option<String> {
    dec_eval(v, 0)
}

fn dec_guard(v: &Vector<'_>) -> Option<String> {
    dec_eval(v, 16)
}

fn dec_eval(v: &Vector<'_>, guard: usize) -> Option<String> {
    // Decimal construction is independent of the operation context in CPython.
    let mut a: Wide = v.left.parse().ok()?;
    let b: Wide = v.right.parse().ok()?;
    let mut ctx = wide_context(v.precision, Rounding::HalfEven);
    match v.op {
        "add" => ctx.add(&mut a, &b),
        "sub" => ctx.sub(&mut a, &b),
        "mul" => ctx.mul(&mut a, &b),
        "div" => ctx.div(&mut a, &b),
        "normalize" => ctx.reduce(&mut a),
        "sqrt" => ctx.sqrt(&mut a),
        "ln" if guard > 0 => {
            let mut work = wide_context(v.precision + guard, Rounding::HalfEven);
            work.ln(&mut a);
            ctx.plus(&mut a);
        }
        "ln" => ctx.ln(&mut a),
        "pow" => ctx.pow(&mut a, &b),
        "ceil" => {
            ctx.set_rounding(Rounding::Ceiling);
            ctx.quantize(&mut a, &b);
        }
        _ => unreachable!(),
    }
    let status: Status = ctx.status();
    if status.invalid_operation() || status.division_by_zero() || status.overflow() {
        return None;
    }
    Some(a.to_string())
}

macro_rules! fast {
    ($name:ident, $ty:ty) => {
        fn $name(v: &Vector<'_>) -> Option<String> {
            let ctx = FastContext::default()
                .with_rounding_mode(FastRound::HalfEven)
                .with_signal_traps(SignalsTraps::empty());
            let a = <$ty>::from_str(v.left, ctx).ok()?;
            let b = <$ty>::from_str(v.right, ctx).ok()?;
            let mut value = match v.op {
                "add" => a + b,
                "sub" => a - b,
                "mul" => a * b,
                "div" => a / b,
                "normalize" => a,
                "sqrt" => a.sqrt(),
                "ln" => a.ln(),
                "pow" => a.powi(v.right.parse().ok()?),
                "ceil" => a.with_rounding_mode(FastRound::Ceiling).quantize(b),
                _ => unreachable!(),
            };
            let excess = value.digits_count().saturating_sub(v.precision);
            if excess > 0 && v.op != "ceil" {
                let scale = value.fractional_digits_count().checked_sub(excess as i16)?;
                value = value.rescale(scale);
                // A carry can add a coefficient digit.
                if value.digits_count() > v.precision {
                    value = value.rescale(scale.checked_sub(1)?);
                }
            }
            if v.op == "normalize" {
                value = value.reduce();
            }
            canonical(&value.to_scientific_notation())
        }
    };
}

fast!(fast128, D128);
fast!(fast256, D256);

fn canonical(value: &str) -> Option<String> {
    let value: Wide = value.parse().ok()?;
    Some(value.to_string())
}

fn arbitrary(v: &Vector<'_>) -> Option<String> {
    let a: BigDecimal = v.left.parse().ok()?;
    let b: BigDecimal = v.right.parse().ok()?;
    let ctx = BigContext::new(NonZeroU64::new(v.precision as u64)?, BigRound::HalfEven);
    let round = |value: BigDecimal| {
        if value.digits() > v.precision as u64 {
            ctx.round_decimal(value)
        } else {
            value
        }
    };
    let value = match v.op {
        "add" => round(a + b),
        "sub" => round(a - b),
        "mul" => round(a * b),
        // Screen a guard-digit approach. Correct rounding requires a remainder
        // check at the target precision, which this adapter does not implement.
        "div" => {
            let guard = ctx.with_precision(NonZeroU64::new(v.precision as u64 + 24)?);
            ctx.round_decimal(a * b.inverse_with_context(&guard))
        }
        "normalize" => ctx.round_decimal(a).normalized(),
        "sqrt" => a.sqrt_with_context(&ctx)?,
        "ceil" => a.with_scale_round(b.as_bigint_and_exponent().1, BigRound::Ceiling),
        "pow" => round(a.powi_with_context(v.right.parse().ok()?, &ctx)),
        "ln" => return None,
        _ => unreachable!(),
    };
    let (coefficient, scale) = value.as_bigint_and_exponent();
    canonical(&format!("{coefficient}E{}", -scale))
}

fn small(v: &Vector<'_>) -> Option<String> {
    let a = Small::from_str_exact(v.left).ok()?;
    let b = Small::from_str_exact(v.right).ok()?;
    let value = match v.op {
        "add" => a.checked_add(b)?,
        "sub" => a.checked_sub(b)?,
        "mul" => a.checked_mul(b)?,
        "div" => a.checked_div(b)?,
        "normalize" => a.normalize(),
        "sqrt" => a.sqrt()?,
        "ln" => a.checked_ln()?,
        "pow" => a.checked_powi(v.right.parse().ok()?)?,
        "ceil" => a.round_dp_with_strategy(b.scale(), RoundingStrategy::ToPositiveInfinity),
        _ => unreachable!(),
    };
    if v.op == "ceil" {
        let mut scaled = value;
        scaled.rescale(b.scale());
        return canonical(&scaled.to_string());
    }
    canonical(&value.to_string())
}

mod depth;
mod fixed;

#[derive(Default)]
struct Counts {
    total: u64,
    mismatches: u64,
    unavailable: u64,
    allocations: u64,
    elapsed: Duration,
    first: Option<String>,
}

type Backend = (&'static str, for<'a> fn(&Vector<'a>) -> Option<String>);

fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("depth") {
        return depth::compare();
    }
    let backends: [Backend; 7] = [
        ("dec", dec_number),
        ("rust_decimal", small),
        ("D128", fast128),
        ("D256", fast256),
        ("dec+guard", dec_guard),
        ("bigdecimal", arbitrary),
        ("fixed12", fixed::evaluate),
    ];
    let mut stats = BTreeMap::<_, Counts>::new();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let fields: Vec<_> = line.split('\t').collect();
        let [suite, precision, op, left, right, expected] = fields[..] else {
            panic!("invalid vector: {line}");
        };
        let v = Vector {
            precision: precision.parse().unwrap(),
            op,
            left,
            right,
            expected,
        };
        for (name, evaluate) in backends {
            let stats = stats
                .entry((name, suite.to_owned(), v.precision, op.to_owned()))
                .or_default();
            let allocations = ALLOCATIONS.load(Relaxed);
            let start = Instant::now();
            let actual = evaluate(&v);
            stats.elapsed += start.elapsed();
            stats.allocations += ALLOCATIONS.load(Relaxed) - allocations;
            stats.total += 1;
            if actual.as_deref() != Some(v.expected) {
                stats.mismatches += 1;
                stats.unavailable += u64::from(actual.is_none());
                stats
                    .first
                    .get_or_insert_with(|| format!("{v:?} => {actual:?}"));
            }
        }
    }
    println!(
        "backend\tsuite\tprecision\top\tcount\tmismatches\tunavailable\tallocations\tns\tfirst"
    );
    for ((name, suite, precision, op), s) in stats {
        println!(
            "{name}\t{suite}\t{precision}\t{op}\t{}\t{}\t{}\t{}\t{}\t{}",
            s.total,
            s.mismatches,
            s.unavailable,
            s.allocations,
            s.elapsed.as_nanos(),
            s.first.as_deref().unwrap_or("")
        );
    }
    Ok(())
}
