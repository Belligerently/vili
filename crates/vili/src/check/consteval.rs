//! Exact constant evaluation (arbitrary-precision integers, exact rationals).

use super::*;

pub(super) fn fold_compare(op: BinaryOp, a: &ConstVal, b: &ConstVal) -> bool {
    use std::cmp::Ordering;
    let ord = match (a, b) {
        (ConstVal::Int(x), ConstVal::Int(y)) => x.partial_cmp(y),
        (ConstVal::Float(x), ConstVal::Float(y)) => x.compare(y),
        (ConstVal::Int(x), ConstVal::Float(y)) => FVal::from_int(x).compare(y),
        (ConstVal::Float(x), ConstVal::Int(y)) => x.compare(&FVal::from_int(y)),
        (ConstVal::Bool(x), ConstVal::Bool(y)) => x.partial_cmp(y),
        (ConstVal::Str(x), ConstVal::Str(y)) => x.partial_cmp(y),
        _ => None,
    };
    match op {
        BinaryOp::Eq => ord == Some(Ordering::Equal),
        BinaryOp::NotEq => ord != Some(Ordering::Equal),
        BinaryOp::Lt => ord == Some(Ordering::Less),
        BinaryOp::LtEq => matches!(ord, Some(Ordering::Less | Ordering::Equal)),
        BinaryOp::Gt => ord == Some(Ordering::Greater),
        BinaryOp::GtEq => matches!(ord, Some(Ordering::Greater | Ordering::Equal)),
        _ => unreachable!(),
    }
}

pub(super) fn fold_arith(op: BinaryOp, a: &ConstVal, b: &ConstVal, t: TypeId) -> Result<ConstVal, String> {
    match (a, b) {
        (ConstVal::Int(x), ConstVal::Int(y)) => Ok(ConstVal::Int(match op {
            BinaryOp::Add => x.add(y),
            BinaryOp::Sub => x.sub(y),
            BinaryOp::Mul => x.mul(y),
            BinaryOp::Quo => x.divrem(y).0,
            BinaryOp::Mod => x.divrem(y).1,
            BinaryOp::ModMod => x.divrem(y).1.add(y).divrem(y).1,
            // Infinite two's-complement semantics, as libtommath's mp_and/mp_or/mp_xor upstream.
            BinaryOp::And => x.bitwise(y, |a, b| a & b),
            BinaryOp::Or => x.bitwise(y, |a, b| a | b),
            BinaryOp::Xor => x.bitwise(y, |a, b| a ^ b),
            BinaryOp::AndNot => x.bitwise(y, |a, b| a & !b),
            _ => unreachable!(),
        })),
        (ConstVal::Float(x), ConstVal::Float(y)) => {
            let r = match (x, y) {
                (FVal::Exact(x), FVal::Exact(y)) => {
                    let q = match op {
                        BinaryOp::Add => x.add(y),
                        BinaryOp::Sub => x.sub(y),
                        BinaryOp::Mul => x.mul(y),
                        BinaryOp::Quo => x.div(y),
                        _ => return Err("operator not valid for floats".into()),
                    };
                    // Upstream `exact_value_rational_arith_result`: oversized results become f64.
                    if q.too_large() { FVal::F64(q.to_f64()) } else { FVal::Exact(Box::new(q)) }
                }
                _ => {
                    let (x, y) = (x.to_f64(), y.to_f64());
                    FVal::F64(match op {
                        BinaryOp::Add => x + y,
                        BinaryOp::Sub => x - y,
                        BinaryOp::Mul => x * y,
                        BinaryOp::Quo => x / y,
                        _ => return Err("operator not valid for floats".into()),
                    })
                }
            };
            Ok(ConstVal::Float(match t.core() {
                Core::F32 => FVal::F64(r.to_f32() as f64),
                Core::F64 => FVal::F64(r.to_f64()),
                _ => r,
            }))
        }
        (ConstVal::Bool(x), ConstVal::Bool(y)) => Ok(ConstVal::Bool(match op {
            BinaryOp::And => x & y,
            BinaryOp::Or => x | y,
            BinaryOp::Xor => x ^ y,
            BinaryOp::AndNot => x & !y,
            _ => return Err("operator not valid for booleans".into()),
        })),
        _ => Err("mixed constant kinds".into()),
    }
}
