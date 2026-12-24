//! The Token lab POSTs calculate temporary projections only. No path
//! accepts a session, a file name, a user-provided URL path or a command.
mod batch;
mod business;
mod cell;
mod cost;
mod delivery;
mod gravity;
mod prepare;
mod ready;
mod stream;
mod trace;
mod window;

use super::{INVALID, Value, fetch, fields};
use serde_json::json;
use std::io::{self, Read};

const INVALID_INPUT: &str = "invalid local Token lab request";

fn read_input(stdin: impl Read) -> Result<Value, &'static str> {
    let mut data = vec![];
    stdin
        .take(8193)
        .read_to_end(&mut data)
        .map_err(|_| INVALID_INPUT)?;
    if data.len() > 8192 {
        return Err(INVALID_INPUT);
    }
    serde_json::from_slice::<super::Unique>(&data)
        .map(|v| v.0)
        .map_err(|_| INVALID_INPUT)
}

enum Query {
    Cost(Value),
    Delivery(Value),
    Allocation(Value),
    Billing(Value),
    Cell(Value),
    Gravity(Value),
    Window(Value),
    Ready(Value),
    Prepare(Value),
    Batch(Value),
    Stream(Value),
}

impl Query {
    fn parse(args: &[String], stdin: impl Read) -> Result<Self, &'static str> {
        match args {
            [op, name] if op == "cost" => cost::input(name, stdin).map(Self::Cost),
            [op, name] if op == "allocation" => {
                business::input(false, name, stdin).map(Self::Allocation)
            }
            [op, name] if op == "billing" => business::input(true, name, stdin).map(Self::Billing),
            [op, name] if op == "cell" => cell::input(name).map(Self::Cell),
            [op, name] if op == "gravity" => gravity::input(name, stdin).map(Self::Gravity),
            [op, name] if op == "batch" => batch::input(name, stdin).map(Self::Batch),
            [op, name] if op == "stream" => stream::input(name, stdin).map(Self::Stream),
            [op, name] if op == "ready" => ready::input(name, stdin).map(Self::Ready),
            [op, name] if op == "prepare" => prepare::input(name, stdin).map(Self::Prepare),
            [op, name] if op == "window" => window::input(name, stdin).map(Self::Window),
            [op, dataset, case, quality] if op == "delivery" => {
                delivery::input(dataset, case, quality).map(Self::Delivery)
            }
            _ => Err(INVALID_INPUT),
        }
    }

    fn parts(&self) -> (&'static str, &Value) {
        match self {
            Self::Cost(input) => ("cost", input),
            Self::Delivery(input) => ("delivery", input),
            Self::Allocation(input) => ("allocation", input),
            Self::Billing(input) => ("billing", input),
            Self::Cell(input) => ("cell", input),
            Self::Gravity(input) => ("gravity", input),
            Self::Window(input) => ("window", input),
            Self::Ready(input) => ("ready", input),
            Self::Prepare(input) => ("prepare", input),
            Self::Batch(input) => ("batch", input),
            Self::Stream(input) => ("stream", input),
        }
    }

    fn request(&self, port: u16) -> String {
        let (kind, input) = self.parts();
        let body = json!({"scope":"platform","input":input}).to_string();
        format!(
            "POST /api/lab/token/{kind} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn check(&self, response: &Value) -> bool {
        fields(
            response,
            &["ok source scope synthetic execution_allowed resource_lease input result"],
        ) && response["ok"] == true
            && response["scope"] == "platform"
            && response["source"] == "tachy.factory.lab.v1"
            && response["synthetic"] == true
            && response["execution_allowed"] == false
            && response["resource_lease"] == false
            && response["input"] == *self.parts().1
            && match self {
                Self::Cost(input) => cost::check(input, &response["result"]),
                Self::Delivery(input) => delivery::check(input, &response["result"]),
                Self::Allocation(input) => business::allocation(input, &response["result"]),
                Self::Billing(input) => business::billing(input, &response["result"]),
                Self::Cell(input) => cell::check(input, &response["result"]),
                Self::Gravity(input) => gravity::check(input, &response["result"]),
                Self::Window(input) => window::check(input, &response["result"]),
                Self::Batch(input) => batch::check(input, &response["result"]),
                Self::Stream(input) => stream::check(input, &response["result"]),
                Self::Ready(input) => ready::check(input, &response["result"]),
                Self::Prepare(input) => prepare::check(input, &response["result"]),
            }
    }
}

pub(super) fn run(port: u16, args: &[String], json: bool) -> Result<(), &'static str> {
    let query = Query::parse(args, io::stdin().lock())?;
    let response = fetch(port, &query.request(port))?;
    if !query.check(&response) {
        return Err(INVALID);
    }
    if json {
        super::super::print_value(response, true);
    } else {
        match query {
            Query::Cost(_) => cost::display(&response["result"]),
            Query::Delivery(_) => delivery::display(&response["result"]),
            Query::Allocation(_) | Query::Billing(_) => business::display(&response["result"]),
            Query::Cell(_) => cell::display(&response["result"]),
            Query::Gravity(_) => gravity::display(&response["result"]),
            Query::Window(_) => window::display(&response["result"]),
            Query::Batch(_) => batch::display(&response["result"]),
            Query::Stream(_) => stream::display(&response["result"]),
            Query::Ready(_) => ready::display(&response["result"]),
            Query::Prepare(_) => prepare::display(&response["result"]),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cell_tests;

#[cfg(test)]
mod window_tests;
