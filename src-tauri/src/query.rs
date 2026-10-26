use crate::models::AppResult;
use sqlparser::{
    ast::{Expr, Query, Statement, Visit, Visitor},
    dialect::MySqlDialect,
    parser::Parser,
};
use std::ops::ControlFlow;

pub fn validate_query(sql: &str) -> AppResult<String> {
    let text = sql.trim();
    if text.is_empty() || text.len() > 20000 {
        return Err("请输入不超过 20000 字节的只读查询".into());
    }
    let upper = text.to_uppercase();
    if ["/*", "--", "#", "@", ":="]
        .iter()
        .any(|s| text.contains(s))
        || upper
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .any(|word| {
                [
                    "INTO",
                    "OUTFILE",
                    "DUMPFILE",
                    "LOCK",
                    "SLEEP",
                    "BENCHMARK",
                    "LOAD_FILE",
                    "GET_LOCK",
                    "RELEASE_LOCK",
                ]
                .contains(&word)
            })
    {
        return Err("仅支持普通只读查询，不允许注释、变量、文件和锁操作".into());
    }
    let statements = Parser::parse_sql(&MySqlDialect {}, text)
        .map_err(|_| "无法解析查询语句，请输入一条有效的只读查询")?;
    if statements.len() != 1 || !matches!(statements[0], Statement::Query(_)) {
        return Err("仅允许一条只读查询".into());
    }
    struct ReadOnly;
    impl Visitor for ReadOnly {
        type Break = String;
        fn pre_visit_statement(&mut self, statement: &Statement) -> ControlFlow<Self::Break> {
            if !matches!(statement, Statement::Query(_)) {
                return ControlFlow::Break("不允许查询中包含写入语句".into());
            }
            ControlFlow::Continue(())
        }
        fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
            if !query.locks.is_empty() {
                return ControlFlow::Break("不允许对第三方数据库加锁".into());
            }
            ControlFlow::Continue(())
        }
        fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<Self::Break> {
            if let Expr::Function(function) = expr {
                const ALLOWED: &[&str] = &[
                    "COUNT",
                    "SUM",
                    "AVG",
                    "MIN",
                    "MAX",
                    "COALESCE",
                    "IFNULL",
                    "NULLIF",
                    "IF",
                    "CONCAT",
                    "CONCAT_WS",
                    "LOWER",
                    "UPPER",
                    "TRIM",
                    "LENGTH",
                    "CHAR_LENGTH",
                    "SUBSTRING",
                    "REPLACE",
                    "ROUND",
                    "ABS",
                    "CEIL",
                    "FLOOR",
                    "NOW",
                    "DATE",
                    "DATE_FORMAT",
                    "YEAR",
                    "MONTH",
                    "DAY",
                    "JSON_EXTRACT",
                    "JSON_UNQUOTE",
                    "VERSION",
                    "DATABASE",
                ];
                if !ALLOWED.contains(&function.name.to_string().to_uppercase().as_str()) {
                    return ControlFlow::Break("查询包含暂未开放的函数".into());
                }
            }
            ControlFlow::Continue(())
        }
    }
    if let ControlFlow::Break(error) = statements[0].visit(&mut ReadOnly) {
        return Err(error);
    }
    Ok(text.trim_end_matches(';').trim_end().to_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normal_selects_are_allowed() {
        for query in [
            "SELECT id FROM orders LIMIT 10",
            "SELECT COUNT(*) FROM orders",
            "SELECT VERSION() AS version, DATABASE() AS db",
            "SELECT ROUND(SUM(amount), 2) FROM orders",
            "SELECT id FROM a WHERE id IN (SELECT id FROM b)",
        ] {
            assert!(validate_query(query).is_ok(), "{query}");
        }
    }
    #[test]
    fn modifying_queries_and_side_effects_are_rejected() {
        for query in [
            "DELETE FROM orders",
            "UPDATE orders SET id=1",
            "SELECT 1; DELETE FROM orders",
            "SELECT 1 INTO OUTFILE '/tmp/x'",
            "SELECT * FROM orders FOR UPDATE",
            "SELECT SLEEP(10)",
            "SELECT @x := 1",
            "SELECT dangerous_function()",
            "SELECT schema.dangerous_function()",
            "SELECT /*!50000 SLEEP(10) */ 1",
            "CALL write_data()",
            "SELECT 1 -- comment",
            "SELECT GET_LOCK('x',10)",
            "SELECT * FROM t LOCK IN SHARE MODE",
            "",
        ] {
            assert!(validate_query(query).is_err(), "{query}");
        }
    }
}
