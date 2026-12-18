//! Fee dues, receipts, NEFT submissions, and the undertaking.

use super::*;
use std::collections::BTreeSet;

fn module_label(id: &str) -> Option<&'static str> {
    match id {
        "1" => Some("Academic"),
        "2" => Some("Hostel"),
        "3" => Some("Transport"),
        _ => None,
    }
}

/// Receipt date as sortable YYYY-MM-DD, or the raw text when it is in no known format.
fn receipt_sort_key(rc: &Value) -> String {
    let raw = pick(
        rc,
        &[
            "paid_date",
            "trans_date",
            "receipt_date",
            "erp_entry_date",
            "date",
        ],
    );
    let day = head(&raw, 10);
    ["%d/%m/%Y", "%Y-%m-%d", "%d-%m-%Y"]
        .iter()
        .find_map(|f| NaiveDate::parse_from_str(&day, f).ok())
        .map_or(raw, |d| d.format("%Y-%m-%d").to_string())
}

type Fees = (Value, Vec<Value>, Value, Value);

/// (fee summary, paid receipts newest first, NEFT submissions, undertaking)
pub(crate) fn fetch_all_fees_and_receipts(me: &Me) -> Res<Fees> {
    let base_p = json!({
        "client": me.client, "br_id": me.br_id, "admnum": me.admno, "user_id": me.admno, "from": "app",
        "hostel_current_active_academic_year": me.year, "year": me.year
    });
    let fee = obj(Some(&me.form(
        FEES,
        merge(json!({"method": "getAllFeesDatas"}), base_p.clone()),
    )?));
    let mut years: BTreeSet<String> = items(&fee["fees_list"])
        .iter()
        .filter(|x| truthy(&x["value"]))
        .map(|x| pystr(&x["value"]))
        .collect();
    years.insert(pystr(&me.year));
    let combos: Vec<(String, &str)> = years
        .iter()
        .rev()
        .flat_map(|y| ["1", "2", "3"].into_iter().map(move |m| (y.clone(), m)))
        .collect();

    let (neft_p, und_p) = (
        json!({"client": me.client, "from": "app", "method": "get_data", "admno": me.admno}),
        json!({"client": me.client, "from": "app", "method": "getData", "admno": me.admno, "br_id": me.br_id}),
    );
    let (replies, (neft, und)) = join2(
        || {
            par_map(8, &combos, |(yr, mod_id)| {
                let p = merge(
                    json!({"method": "getAllReceipts"}),
                    merge(
                        base_p.clone(),
                        json!({"acad_year": yr, "module_id": mod_id, "page": "1", "reciept_type": "1"}),
                    ),
                );
                me.form_opt(FEES, p)
            })
        },
        || {
            join2(
                || me.post_opt(NEFT, neft_p),
                || me.post_opt(UNDERTAKING, und_p),
            )
        },
    );

    let mut receipts: Vec<Value> = vec![];
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for ((yr, mod_id), res) in combos.iter().zip(replies) {
        let Ok(res) = res else { continue };
        for item in items(&res["finalReceiptArray"]) {
            if !item.is_object() {
                continue;
            }
            let rid = or_str(item, &["transid", "trans_id"]);
            if seen.insert(format!("{mod_id}:{rid}:{}", gs(item, "rec_no"))) {
                receipts.push(merge(
                    json!({"_module_id": mod_id, "_query_year": yr}),
                    item.clone(),
                ));
            }
        }
    }
    receipts.sort_by_cached_key(|rc| std::cmp::Reverse(receipt_sort_key(rc)));
    Ok((
        fee,
        receipts,
        obj(neft.ok().as_ref()),
        obj(und.ok().as_ref()),
    ))
}

fn show_receipt_detail(
    me: &Me,
    w: &mut dyn Write,
    receipts: &[Value],
    query: &str,
    as_json: bool,
) -> Res<()> {
    let ql = query.trim().to_lowercase();
    let has =
        |rc: &Value, keys: &[&str]| keys.iter().any(|_| false) || ql_in(&ql, &or_str(rc, keys));
    let Some(rc) = receipts.iter().find(|r| {
        ql_in(&ql, &blank(&r["transid"]))
            || ql_in(&ql, &blank(&r["trans_id"]))
            || has(r, &["rec_no", "receipt_no", "receiptNo"])
    }) else {
        return Err(format!("no receipt matching {}", repr_s(query)));
    };
    let client = me.client.to_lowercase();
    let mod_id = or_str(rc, &["moduleId", "module_id", "_module_id"]);
    let mod_id = if mod_id.is_empty() {
        "1".to_string()
    } else {
        mod_id
    };
    let ep = if blank(&rc["moduleparam"]).to_lowercase() == "misc" {
        RECEIPT_MISC
    } else if ["gu", "gustudent", "gustudentapp"].contains(&client.as_str()) {
        RECEIPT_GU
            .iter()
            .find(|(k, _)| *k == mod_id)
            .map_or(RECEIPT_LEDGER, |(_, v)| v)
    } else if client == "mrei" {
        RECEIPT_MREI
            .iter()
            .find(|(k, _)| *k == mod_id)
            .map_or(RECEIPT_LEDGER, |(_, v)| v)
    } else {
        RECEIPT_LEDGER
    };
    let payload = json!({
        "client": me.client, "br_id": me.br_id, "admnum": me.admno, "user_id": me.admno, "from": "app",
        "hostel_current_active_academic_year": me.year, "year": me.year,
        "trans_no": blank(&rc["trans_id"]),
        "academicyear": alt(or_str(rc, &["acadYear", "_query_year"]), pystr(&me.year)),
        "collectiongrp": "", "receiptId": blank(&rc["transid"])
    });
    let mut html = me.text(ep, payload.clone(), true)?;
    if html_text(&html).is_empty() && ep != RECEIPT_LEDGER {
        html = me.text(RECEIPT_LEDGER, payload, true)?;
    }
    if as_json {
        return dump_to(w, json!({"receipt": rc, "html": html}));
    }
    say!(
        w,
        "{}",
        paint(
            "1",
            &format!(
                "Receipt {}",
                alt(or_str(rc, &["rec_no", "transid"]), query.to_string())
            )
        )
    );
    for ln in html_text(&html) {
        say!(w, "  {ln}");
    }
    Ok(())
}

fn ql_in(needle: &str, hay: &str) -> bool {
    hay.to_lowercase().contains(needle)
}

pub fn fees(cx: &Ctx, w: &mut dyn Write, target: &[String]) -> Res<()> {
    let me = cx.me(false)?;
    me.need(&["admno", "br_id", "year"])?;
    let (fee, receipts, neft, und) = fetch_all_fees_and_receipts(&me)?;
    if let Some(first) = target.first() {
        let rid = if target.len() > 1 && first.to_lowercase() == "receipt" {
            &target[1]
        } else {
            first
        };
        return show_receipt_detail(&me, w, &receipts, rid, cx.json);
    }
    if cx.json {
        return dump_to(
            w,
            json!({"fees": fee, "receipts": receipts, "neft": neft, "undertaking": und}),
        );
    }

    let tbl = &fee["tblDta"];
    let out_amt = num(&tbl["total_out_amt"]);
    if out_amt <= 0.0 {
        say!(
            w,
            "{}: {} (no pending dues)",
            paint("1", "Dues"),
            paint("32", "₹0")
        );
    } else {
        say!(
            w,
            "{}: {}",
            paint("1", "Total pending dues"),
            paint("31", &money(&Value::from(out_amt)))
        );
        let buckets = [
            ("Academic", "academic_outstanding"),
            ("Academic Misc", "academic_misc_outstanding"),
            ("Hostel", "hostel_outstanding"),
            ("Hostel Misc", "hostel_misc_outstanding"),
            ("Transport", "transport_outstanding"),
            ("Transport Misc", "transport_misc_outstanding"),
        ];
        for (label, k) in buckets {
            if num(&tbl[k]) > 0.0 {
                say!(w, "  {} {}", ljust(label, 16), money(&tbl[k]));
            }
        }
        let owing: Vec<&Value> = items(&fee["fees_list"])
            .iter()
            .filter(|x| num(&x["BalAmount"]) > 0.0)
            .collect();
        if !owing.is_empty() {
            let mut rows = vec![vec![
                "Year".to_string(),
                "Module".into(),
                "Head".into(),
                "Balance".into(),
            ]];
            rows.extend(owing.iter().map(|x| {
                vec![
                    gs(x, "value"),
                    gs(x, "mod").trim().to_string(),
                    gs(x, "headName"),
                    money(&x["BalAmount"]),
                ]
            }));
            for ln in grid(&rows) {
                say!(w, "  {ln}");
            }
        }
    }

    if und.is_object() && truthy(&und) {
        let u_stat = pick(&und, &["undertaking_status", "status", "message", "msg"]);
        let pend = if truthy(&und["is_fee_pending"]) {
            "pending fee"
        } else {
            "clear"
        };
        say!(
            w,
            "{}: {}",
            paint("1", "Undertaking"),
            alt(u_stat, pend.to_string())
        );
    }

    if !receipts.is_empty() {
        let mut total_paid = 0.0;
        let mut rows = vec![vec![
            "Receipt".to_string(),
            "Date".into(),
            "Module".into(),
            "Year".into(),
            "Amount".into(),
            "Mode".into(),
        ]];
        for rc in &receipts {
            let amt = first_truthy(&[&rc["amount"], &rc["paid_amt"], &rc["total_amount"]]);
            total_paid += num(amt);
            let mod_name =
                module_label(&blank(first_truthy(&[&rc["moduleId"], &rc["_module_id"]])))
                    .map_or_else(|| blank(&rc["module_name"]), str::to_string);
            let date = head(
                &pick(rc, &["paid_date", "trans_date", "receipt_date", "date"]),
                10,
            );
            rows.push(vec![
                pick(rc, &["rec_no", "receipt_no", "receiptNo", "transid"]),
                if date.is_empty() { "–".into() } else { date },
                mod_name,
                pick(rc, &["acadYear", "_query_year"]),
                money(if truthy(amt) { amt } else { &Value::Null }),
                pick_or(rc, &["mode", "pay_mode", "payment_mode"], "–"),
            ]);
        }
        say!(
            w,
            "\n{}   total {}",
            paint("1", &format!("Paid receipts ({})", receipts.len())),
            money(&Value::from(total_paid))
        );
        for ln in grid(&rows) {
            say!(w, "  {ln}");
        }
        say!(
            w,
            "{}",
            paint(
                "2",
                "\nRun `icems fees <receipt_no>` to inspect an itemized receipt."
            )
        );
    }

    let neft_rows = if neft.is_object() {
        &neft["neft_data"]
    } else {
        &neft
    };
    if neft_rows.as_array().is_some_and(|a| !a.is_empty()) {
        let mut rows = vec![vec![
            "Date".to_string(),
            "Type".into(),
            "Amount".into(),
            "Trans No".into(),
            "Reconciled".into(),
        ]];
        for x in items(neft_rows).iter().filter(|x| x.is_object()) {
            rows.push(vec![
                head(&pick(x, &["submitDate", "date"]), 10),
                pick_or(x, &["type_of_loan", "fee_type"], "–"),
                money(&x["amount"]),
                pick_or(x, &["trans_no", "utr_no", "transaction_no"], "–"),
                pick_or(x, &["reconc", "status"], "–"),
            ]);
        }
        say!(
            w,
            "\n{}",
            paint("1", &format!("NEFT submissions ({})", rows.len() - 1))
        );
        for ln in grid(&rows) {
            say!(w, "  {ln}");
        }
    }
    Ok(())
}
