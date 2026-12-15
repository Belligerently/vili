//! FuncBuilder: flat instruction storage must give every block exactly its own
//! instructions, in emission order, however block emission is interleaved (M3A).

use oir::{CallConv, FuncBuilder, InstKind, Linkage, Sig, Term, Ty};

fn imm(f: &oir::Func, b: usize) -> Vec<u64> {
    f.block_insts(b)
        .iter()
        .map(|i| match i.kind {
            InstKind::Iconst { imm, .. } => imm,
            _ => panic!("unexpected instruction"),
        })
        .collect()
}

#[test]
fn interleaved_blocks_keep_their_instructions() {
    let mut b = FuncBuilder::new("f".into(), Sig::simple(vec![], None, CallConv::C), Linkage::Local);
    let k = |b: &mut FuncBuilder, v: u64| {
        b.ins(InstKind::Iconst { ty: Ty::I64, imm: v }, Ty::I64);
    };
    let (b1, b2, b3) = (b.new_block(), b.new_block(), b.new_block());
    k(&mut b, 1); // entry is the tail
    b.switch_to(b1);
    k(&mut b, 10); // pending: entry is still open
    b.switch_to(b0());
    k(&mut b, 2); // back to the tail
    b.switch_to(b1);
    k(&mut b, 11);
    b.terminate(Term::Ret(None)); // seals b1 while entry is the open tail
    b.switch_to(b0());
    k(&mut b, 3); // entry now continues in its pending vector
    b.terminate(Term::Jump(b1));
    b.switch_to(b2);
    k(&mut b, 20); // b2 becomes the tail
    b.switch_to(b3);
    k(&mut b, 30);
    b.switch_to(b2);
    k(&mut b, 21);
    b.terminate(Term::Ret(None));
    // b3 left open: finish seals it as unreachable.
    let f = b.finish();
    assert_eq!(imm(&f, 0), [1, 2, 3]);
    assert_eq!(imm(&f, 1), [10, 11]);
    assert_eq!(imm(&f, 2), [20, 21]);
    assert_eq!(imm(&f, 3), [30]);
    assert_eq!(f.blocks[3].term, Term::Unreachable);
    assert_eq!(f.inst_count(), 8);
    assert_eq!(f.insts.len(), 8, "no instruction stored twice or lost");
    // Value ids follow emission order regardless of storage order.
    let ids: Vec<u32> = (0..4).flat_map(|b| f.block_insts(b).iter().map(|i| i.result.unwrap().0).collect::<Vec<_>>()).collect();
    assert_eq!(ids, [0, 2, 4, 1, 3, 5, 7, 6]);
}

fn b0() -> oir::BlockId {
    oir::BlockId(0)
}
