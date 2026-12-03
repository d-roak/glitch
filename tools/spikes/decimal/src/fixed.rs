use super::{canonical, Vector, Wide};

const SCALE: u32 = 12;
const UNIT: i128 = 10_i128.pow(SCALE);

fn parse(value: &str) -> Option<i128> {
    let decimal: Wide = value.parse().ok()?;
    // Use the common formatting adapter for input decoding only. Trim
    // representational zeros before checking whether the value fits.
    let mut text = decimal.to_standard_notation_string();
    let places = if let Some((whole, fraction)) = text.split_once('.') {
        let fractional = fraction.trim_end_matches('0');
        let places = fractional.len().try_into().ok()?;
        text = format!("{whole}{fractional}");
        places
    } else {
        0
    };
    let coefficient = text.parse::<i128>().ok()?;
    let scale = SCALE.checked_sub(places)?;
    coefficient.checked_mul(10_i128.checked_pow(scale)?)
}

fn rounded(numerator: i128, denominator: i128, ceiling: bool) -> Option<i128> {
    let quotient = numerator.checked_div(denominator)?;
    let remainder = numerator.checked_rem(denominator)?;
    let positive = numerator.is_negative() == denominator.is_negative();
    let magnitude = remainder.unsigned_abs();
    let half_order = magnitude.cmp(&(denominator.unsigned_abs() - magnitude));
    let increment = if ceiling {
        remainder != 0 && positive
    } else {
        half_order.is_gt() || (half_order.is_eq() && quotient % 2 != 0)
    };
    quotient.checked_add(if increment {
        if positive {
            1
        } else {
            -1
        }
    } else {
        0
    })
}

pub(super) fn evaluate(v: &Vector<'_>) -> Option<String> {
    let a = parse(v.left)?;
    let b = parse(v.right)?;
    let result = match v.op {
        "add" => a.checked_add(b)?,
        "sub" => a.checked_sub(b)?,
        "mul" => rounded(a.checked_mul(b)?, UNIT, false)?,
        "div" => rounded(a.checked_mul(UNIT)?, b, false)?,
        "normalize" => a,
        "ceil" => {
            let quantum: Wide = v.right.parse().ok()?;
            let shift: u32 = (SCALE as i32 + quantum.exponent()).try_into().ok()?;
            let units = rounded(a, 10_i128.checked_pow(shift)?, true)?;
            return canonical(&format!("{units}E{}", quantum.exponent()));
        }
        "pow" | "sqrt" | "ln" => return None,
        _ => unreachable!(),
    };
    let mut coefficient = result;
    let mut scale = SCALE;
    while scale > 0 && coefficient % 10 == 0 {
        coefficient /= 10;
        scale -= 1;
    }
    canonical(&format!("{coefficient}E-{scale}"))
}
