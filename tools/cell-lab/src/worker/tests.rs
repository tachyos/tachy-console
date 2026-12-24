use super::*;

#[test]
fn a_matching_count_cannot_replace_the_original_process_member_or_manifest() {
    let plan = plan();
    let local = plan.members[3];
    let expected = Identity::new(&plan, local, 19);
    let cmd = Request {
        node: 4,
        seq: 9,
        now: 130,
        op: Some(Op::FinishAlpha),
    };
    let mut r = Response {
        identity: Identity::new(&plan, local, 19),
        request: cmd,
        effect: Some(Effect::Finished),
        occupied: 1,
        alpha_held: false,
        beta_held: true,
    };
    assert_eq!(r.check(&expected, cmd), Ok(()));
    for wrong in [
        Identity::new(&plan, local, 18),
        Identity::new(&plan, plan.members[2], 19),
        {
            let mut other = plan.clone();
            other.members[0].generation += 1;
            Identity::new(&other, local, 19)
        },
    ] {
        r.identity = wrong;
        assert!(r.check(&expected, cmd).is_err());
    }
    r.identity = Identity::new(&plan, local, 19);
    assert!(r.check(&expected, Request { seq: 10, ..cmd }).is_err());
    assert!(r.check(&expected, Request { now: 131, ..cmd }).is_err());
    r.alpha_held = true;
    r.beta_held = false;
    assert!(r.check(&expected, cmd).is_err());
}

#[test]
fn corrupt_bytes_can_only_end_the_original_transfer() {
    let plan = plan();
    let expected = Identity::new(&plan, plan.members[3], 42);
    let request = Request {
        node: 4,
        seq: 7,
        now: 100,
        op: Some(Op::FailedVerification),
    };
    let mut response = Response {
        identity: Identity::new(&plan, plan.members[3], 42),
        request,
        effect: Some(Effect::TransferDone),
        occupied: 2,
        alpha_held: true,
        beta_held: true,
    };
    assert_eq!(response.check(&expected, request), Ok(()));
    for wrong in [Effect::Visible, Effect::Consuming, Effect::Finished] {
        response.effect = Some(wrong);
        assert!(response.check(&expected, request).is_err());
    }
}

#[test]
fn anonymous_pipes_require_bounded_named_frames() {
    let mut valid = vec![];
    write(&mut valid, &Request::hello(1)).unwrap();
    assert!(read::<Request>(&mut valid.as_slice()).unwrap() == Request::hello(1));
    for mut bytes in [
        b"{}\n".as_slice(),
        b"[1,0,0,null]\n",
        b"{\"node\":1,\"seq\":0,\"now\":0}\n",
        b"{\"node\":1,\"seq\":0,\"now\":0,\"op\":null,\"op\":null}\n",
        &valid[..valid.len() - 1],
        &[b'x'; MAX_FRAME as usize + 1],
    ] {
        assert!(read::<Request>(&mut bytes).is_err());
    }
}
