//! One local settlement and its sole permitted refund. A replay begins
//! with no settlement evidence and ends at the requested revision.
use tachy_console_contracts::billing::{BillingError, HistoryRow};

const RENTAL: u64 = 32 * 1200;
const OTHER: u64 = 1600;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Refund {
    key: &'static str,
    amount: u64,
}

const REFUND: Refund = Refund {
    key: "settlement-3/refund-4",
    amount: 200,
};

#[derive(Default)]
struct Settlement {
    net: Option<u64>,
    posted: Option<Refund>,
    duplicates: u8,
}

impl Settlement {
    fn apply(&mut self, event: Refund) -> Result<(), BillingError> {
        if let Some(stored) = self.posted {
            // This closed scenario admits only one adjustment. Its key
            // and full original content must match before counting a replay.
            if stored != event {
                return Err(BillingError::ConflictingAdjustment);
            }
            self.duplicates = self
                .duplicates
                .checked_add(1)
                .ok_or(BillingError::OutOfRange)?;
            return Ok(());
        }
        let previous = self.net.ok_or(BillingError::ConflictingAdjustment)?;
        let amount = previous
            .checked_sub(event.amount)
            .ok_or(BillingError::OutOfRange)?;
        self.net = Some(amount);
        self.posted = Some(event);
        Ok(())
    }
}

pub(super) fn replay(
    quoted: u64,
    commitment: u64,
    through: u8,
    repeat: bool,
) -> Result<(Vec<HistoryRow>, u8), BillingError> {
    let accrued = quoted.max(commitment);
    let mut settlement = Settlement::default();
    let mut cash = None;
    let mut rows = Vec::with_capacity(usize::from(through));
    for revision in 1..=through {
        match revision {
            3 => settlement.net = Some(accrued),
            4 => {
                settlement.apply(REFUND)?;
                if repeat {
                    settlement.apply(REFUND)?;
                }
            }
            5 => cash = settlement.net,
            _ => {}
        }
        let estimated = revision == 1;
        // The supplier invoice replaces the estimate over the same service.
        let supplier = if estimated { 2500 } else { 2000 };
        let cost = RENTAL + OTHER + supplier;
        // Validated commitment caps net settlement at 1,000,000 fen.
        let margin = settlement.net.map(|net| net as i64 - cost as i64);
        rows.push(HistoryRow {
            revision,
            cost,
            quoted,
            accrued,
            settled: settlement.net,
            cash,
            margin,
            rental: RENTAL,
            other: OTHER,
            supplier,
            estimated,
            refund: settlement.posted.map_or(0, |event| event.amount),
        });
    }
    Ok((rows, settlement.duplicates))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mismatched_refund_replay_cannot_change_cash_or_count_as_duplicate() {
        let mut sale = Settlement::default();
        assert_eq!(sale.apply(REFUND), Err(BillingError::ConflictingAdjustment));
        sale.net = Some(1848);
        sale.apply(REFUND).unwrap();
        for invalid in [
            Refund {
                amount: 201,
                ..REFUND
            },
            Refund {
                key: "another-refund",
                ..REFUND
            },
        ] {
            assert_eq!(
                sale.apply(invalid),
                Err(BillingError::ConflictingAdjustment)
            );
            assert_eq!((sale.net, sale.duplicates), (Some(1648), 0));
        }
        sale.apply(REFUND).unwrap();
        assert_eq!((sale.net, sale.duplicates), (Some(1648), 1));
    }
}
