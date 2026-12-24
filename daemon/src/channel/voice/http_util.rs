//! Shared JSON/problem response helpers for voice routes.

use std::net::TcpStream;

use crate::json::Json;
use crate::voice::RouteError;

use crate::channel::problem::Problem;
use crate::channel::routes;

pub(super) fn respond(stream: &mut TcpStream, status: u16, value: Json) {
    routes::respond(stream, status, &value);
}

pub(super) fn respond_result(
    stream: &mut TcpStream,
    result: Result<Json, RouteError>,
) -> Result<(), String> {
    match result {
        Ok(value) => {
            respond(stream, 200, value);
            Ok(())
        }
        Err(error) => {
            report(stream, error);
            Ok(())
        }
    }
}

pub(super) fn respond_status(
    stream: &mut TcpStream,
    status: u16,
    result: Result<Json, RouteError>,
) -> Result<(), String> {
    match result {
        Ok(value) => {
            respond(stream, status, value);
            Ok(())
        }
        Err(error) => {
            report(stream, error);
            Ok(())
        }
    }
}

pub(super) fn report(stream: &mut TcpStream, error: RouteError) {
    routes::respond_problem(stream, error.0, Problem::new(error.1, error.2));
}
