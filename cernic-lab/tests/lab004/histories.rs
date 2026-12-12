use crate::support004::*;
use std::collections::BTreeMap;
#[derive(Default)]
pub(crate) struct HistoryStats {
    pub(crate) histories: u64,
    commands: u64,
    harness_rejections: u64,
    primary_calls: u64,
    success: u64,
    api_rejections: u64,
    invariant_checks: u64,
    final_checks: u64,
    operations: [u64; 7],
    diagnostics: BTreeMap<&'static str, u64>,
    established: u64,
    discharged: u64,
}
impl HistoryStats {
    pub(crate) fn print(&self, domain: &str) {
        let diagnostics = self
            .diagnostics
            .iter()
            .map(|(k, v)| format!("\"{k}\":{v}"))
            .collect::<Vec<_>>()
            .join(",");
        println!("LAB004_STATS {{\"domain\":\"{domain}\",\"cases\":{},\"commands\":{},\"harness_rejections\":{},\"primary_calls\":{},\"successful_commands\":{},\"api_rejections\":{},\"invariant_checks\":{},\"final_checks\":{},\"operations\":{:?},\"obligations_established\":{},\"obligations_discharged\":{},\"diagnostics\":{{{diagnostics}}}}}",self.histories,self.commands,self.harness_rejections,self.primary_calls,self.success,self.api_rejections,self.invariant_checks,self.final_checks,self.operations,self.established,self.discharged);
    }
}
// Independent oracle: two Booleans and obligation arithmetic; no production
// transition helper or representation journal is used to compute expectations.
pub(crate) fn run_history(commands: &[usize], stats: &mut HistoryStats) {
    let context = Context::default();
    let registry = StructRegistry::new(&context);
    let mut m = model(&registry);
    let (p, _) = root(&mut m, &scalar());
    let (temporary, _) = root(&mut m, &scalar());
    let mut live = false;
    let mut reserved = false;
    let mut value = None;
    let mut preparation = None;
    let mut established = 0;
    let mut discharged = 0;
    stats.histories += 1;
    for &command in commands {
        stats.commands += 1;
        stats.operations[command] += 1;
        let expected = match command {
            0 => !live,
            1 => live,
            2..=4 => live && !reserved,
            5 | 6 => reserved,
            _ => unreachable!(),
        };
        let before = m.metrics();
        let result: Option<cernic_lab::initialization::Result<()>> = match command {
            0 => {
                stats.primary_calls += 1;
                Some(
                    m.initialize(
                        &p,
                        &m.assume(&p, Operation::Initialize).unwrap(),
                        Evidence::Primitive(RawRepresentation::Bits(0)),
                        Lifecycle {
                            resource: true,
                            ..Lifecycle::default()
                        },
                    )
                    .map(|v| {
                        value = Some(v);
                    }),
                )
            }
            1 => {
                stats.primary_calls += 1;
                Some(m.observe(&p).map(|_| ()))
            }
            2 => value.as_ref().map(|v| {
                stats.primary_calls += 1;
                m.mutate(
                    v,
                    &m.assume(&p, Operation::Mutate).unwrap(),
                    RawRepresentation::Bits(5),
                )
            }),
            3 => value.as_ref().map(|v| {
                stats.primary_calls += 1;
                m.destroy(v, &m.assume(&p, Operation::Destroy).unwrap())
            }),
            4 => value.as_ref().map(|v| {
                stats.primary_calls += 1;
                m.reserve_replacement(v, &temporary, &m.assume(&p, Operation::Replace).unwrap())
                    .map(|new| {
                        stats.primary_calls += 1;
                        initialize(&mut m, &temporary, true);
                        preparation = Some(new);
                    })
            }),
            5 => preparation.as_ref().map(|prep| {
                stats.primary_calls += 1;
                m.commit_replacement(prep).map(|v| {
                    value = Some(v);
                })
            }),
            6 => preparation.as_ref().map(|prep| {
                stats.primary_calls += 1;
                m.fail_replacement(prep)
            }),
            _ => unreachable!(),
        };
        assert_eq!(
            result.as_ref().is_some_and(|r| r.is_ok()),
            expected,
            "commands={commands:?} at {command}"
        );
        if expected {
            stats.success += 1;
            match command {
                0 => {
                    live = true;
                    established += 1;
                }
                3 => {
                    live = false;
                    discharged += 1;
                }
                4 => {
                    reserved = true;
                    established += 1;
                }
                5 | 6 => {
                    reserved = false;
                    preparation = None;
                    discharged += 1;
                }
                _ => {}
            }
        } else {
            assert_eq!(before, m.metrics());
            if let Some(Err(e)) = result {
                stats.api_rejections += 1;
                *stats.diagnostics.entry(e.code()).or_default() += 1;
            } else {
                stats.harness_rejections += 1;
            }
        }
        assert_eq!(
            m.condition(&p).unwrap(),
            if live {
                Condition::Initialized
            } else {
                Condition::Vacant
            }
        );
        assert_eq!(
            m.condition(&temporary).unwrap(),
            if reserved {
                Condition::Initialized
            } else {
                Condition::Vacant
            }
        );
        assert_eq!(
            m.metrics().outstanding,
            usize::from(live) + usize::from(reserved)
        );
        assert_eq!(m.metrics().obligations, established);
        assert_eq!(established - discharged, m.metrics().outstanding);
        m.check_invariants().unwrap();
        stats.invariant_checks += 1;
    }
    stats.established += established as u64;
    stats.discharged += discharged as u64;
    m.check_invariants().unwrap();
    stats.final_checks += 1;
}
#[test]
fn exhaustive_f_seven_command_histories_137257() {
    let mut stats = HistoryStats::default();
    for len in 0..=6 {
        for encoded in 0..7usize.pow(len) {
            let mut n = encoded;
            let mut commands = vec![];
            for _ in 0..len {
                commands.push(n % 7);
                n /= 7;
            }
            run_history(&commands, &mut stats);
        }
    }
    assert_eq!(stats.histories, 137257);
    assert_eq!(
        stats.commands,
        (0..=6).map(|n| u64::from(n) * 7u64.pow(n)).sum::<u64>()
    );
    assert_eq!(
        stats.commands,
        stats.success + stats.api_rejections + stats.harness_rejections
    );
    stats.print("F");
}
