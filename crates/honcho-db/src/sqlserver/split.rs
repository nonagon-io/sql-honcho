//! Splits a script into batches on `GO` lines, the way sqlcmd and SSMS do.
//! The server never sees `GO`; everything between two of them is one batch.

use crate::script::Statement;

pub fn split(sql: &str) -> Vec<Statement<'_>> {
    let b = sql.as_bytes();
    let mut out = Vec::new();
    let mut line = 1u32;
    let mut i = 0;
    // first non-blank byte of the current batch, and its line
    let mut start: Option<(usize, u32)> = None;
    // comments alone don't make a batch worth sending
    let mut has_code = false;
    let mut at_line_start = true;

    while i < b.len() {
        if at_line_start {
            at_line_start = false;
            if let Some((count, eol)) = go_line(sql, i) {
                if let Some((s, l)) = start.take() {
                    if has_code {
                        let text = sql[s..i].trim_end();
                        for _ in 0..count {
                            out.push(Statement {
                                text,
                                start: s,
                                line: l,
                            });
                        }
                    }
                }
                has_code = false;
                i = eol;
                continue;
            }
        }
        let c = b[i];
        if c == b'\n' {
            line += 1;
            at_line_start = true;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        start.get_or_insert((i, line));
        match c {
            b'\'' | b'"' | b'[' => {
                has_code = true;
                let close = if c == b'[' { b']' } else { c };
                i += 1;
                while i < b.len() {
                    if b[i] == close {
                        // doubled closer is an escaped one
                        if b.get(i + 1) == Some(&close) {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    if b[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'-' if b.get(i + 1) == Some(&b'-') => i = line_end(b, i),
            b'/' if b.get(i + 1) == Some(&b'*') => {
                // T-SQL block comments nest
                let mut depth = 1;
                i += 2;
                while i < b.len() && depth > 0 {
                    if b[i..].starts_with(b"/*") {
                        depth += 1;
                        i += 2;
                    } else if b[i..].starts_with(b"*/") {
                        depth -= 1;
                        i += 2;
                    } else {
                        if b[i] == b'\n' {
                            line += 1;
                        }
                        i += 1;
                    }
                }
            }
            _ => {
                has_code = true;
                i += 1;
            }
        }
    }
    if let Some((s, l)) = start {
        if has_code {
            out.push(Statement {
                text: sql[s..].trim_end(),
                start: s,
                line: l,
            });
        }
    }
    out
}

/// If the line starting at `i` is a `GO` separator, how many times to run
/// the batch before it (`GO 3`), and where the line ends (before its `\n`).
fn go_line(sql: &str, i: usize) -> Option<(u32, usize)> {
    let eol = sql[i..].find('\n').map_or(sql.len(), |p| i + p);
    let line = sql[i..eol].trim();
    let rest = line.get(..2).filter(|w| w.eq_ignore_ascii_case("go"))?;
    let rest = line[rest.len()..].split("--").next().unwrap_or("").trim();
    let count = match rest {
        "" => 1,
        n => n.parse().ok().filter(|&n| n > 0)?,
    };
    Some((count, eol))
}

// Words that start a T-SQL statement. FETCH and OPEN are left out because
// they also appear inside SELECT (OFFSET ... FETCH NEXT).
const STATEMENT_STARTS: &[&str] = &[
    "ALTER",
    "BACKUP",
    "BEGIN",
    "BULK",
    "CHECKPOINT",
    "COMMIT",
    "CREATE",
    "DBCC",
    "DECLARE",
    "DELETE",
    "DENY",
    "DROP",
    "EXEC",
    "EXECUTE",
    "GRANT",
    "IF",
    "INSERT",
    "KILL",
    "MERGE",
    "PRINT",
    "RAISERROR",
    "RECONFIGURE",
    "RESTORE",
    "REVOKE",
    "ROLLBACK",
    "SELECT",
    "SET",
    "SHUTDOWN",
    "THROW",
    "TRUNCATE",
    "UPDATE",
    "USE",
    "WAITFOR",
    "WHILE",
    "WITH",
];

/// The batch cut before every word that can start a statement, for the
/// read-only check: T-SQL needs no `;` between statements, so
/// `SELECT 1 DROP TABLE t` is two of them. Subqueries get cut too, which
/// only makes the check stricter.
pub fn statements<'a>(batch: &Statement<'a>) -> Vec<Statement<'a>> {
    let sql = batch.text;
    let b = sql.as_bytes();
    let mut cuts = vec![0];
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            b'\'' | b'"' | b'[' => {
                let close = if c == b'[' { b']' } else { c };
                i += 1;
                while i < b.len() {
                    if b[i] == close {
                        if b.get(i + 1) == Some(&close) {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                i += 1;
            }
            b'-' if b.get(i + 1) == Some(&b'-') => i = line_end(b, i),
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i = sql[i + 2..].find("*/").map_or(b.len(), |p| i + 2 + p + 2);
            }
            _ if c.is_ascii_alphabetic() || c == b'_' || c == b'@' || c == b'#' => {
                let start = i;
                while i < b.len()
                    && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'_' | b'@' | b'#' | b'$'))
                {
                    i += 1;
                }
                let word = &sql[start..i];
                let qualified = start > 0 && b[start - 1] == b'.';
                if start > 0
                    && !qualified
                    && STATEMENT_STARTS
                        .iter()
                        .any(|k| k.eq_ignore_ascii_case(word))
                {
                    cuts.push(start);
                }
            }
            _ => i += 1,
        }
    }
    cuts.push(b.len());
    cuts.windows(2)
        .filter_map(|w| {
            let text = sql[w[0]..w[1]].trim_end();
            (!text.is_empty()).then(|| Statement {
                text,
                start: batch.start + w[0],
                line: batch.line + sql[..w[0]].matches('\n').count() as u32,
            })
        })
        .collect()
}

/// The statements of a batch, each in one piece, for asking about the ones
/// that change something. [`statements`] cuts too often for that: it would
/// ask about the UPDATE in `ON UPDATE CASCADE`, and split an UPDATE from its
/// WHERE.
pub fn whole_statements<'a>(batch: &Statement<'a>) -> Vec<Statement<'a>> {
    let sql = batch.text;
    let tokens = tokens(sql);
    let mut found: Vec<(usize, usize)> = Vec::new();
    // the statement being read: its first byte, and the end of its last token
    let mut current: Option<(usize, usize)> = None;
    let mut head = Head::default();
    let (mut parens, mut cases) = (0usize, 0usize);
    for (i, t) in tokens.iter().enumerate() {
        let mut starts = current.is_none();
        match t.kind {
            Kind::End => {
                found.extend(current.take());
                (parens, cases) = (0, 0);
                continue;
            }
            Kind::Open => parens += 1,
            Kind::Close => parens = parens.saturating_sub(1),
            // no statement starts inside parentheses
            Kind::Word if parens == 0 && !after_dot(&tokens, i) => {
                if t.is("CASE") {
                    cases += 1;
                } else if t.is("END") && cases > 0 {
                    cases -= 1;
                } else if t.is("END") || (t.is("ELSE") && cases == 0) {
                    starts = true;
                } else if let Some(word) = STATEMENT_STARTS.iter().find(|k| t.is(k)) {
                    starts |= !head.takes(word, &tokens, i);
                }
            }
            _ => {}
        }
        if starts {
            found.extend(current.take());
            current = Some((t.start, t.end()));
            head = Head::new(&tokens, i);
            if defines_routine(&tokens[i..]) {
                // it has to be the only statement of its batch, and what is
                // in the body doesn't run now
                let last = tokens.iter().rfind(|t| t.kind != Kind::End);
                current = Some((t.start, last.map_or(t.end(), Token::end)));
                break;
            }
        } else if let Some((_, end)) = &mut current {
            *end = t.end();
            if parens == 0 && t.kind == Kind::Word {
                head.read(t);
            }
        }
    }
    found.extend(current);

    let (mut line, mut counted) = (batch.line, 0);
    found
        .into_iter()
        .map(|(start, end)| {
            line += sql[counted..start].matches('\n').count() as u32;
            counted = start;
            Statement {
                text: &sql[start..end],
                start: batch.start + start,
                line,
            }
        })
        .collect()
}

/// What the statement being read starts with, to tell its own clauses from
/// the next statement.
#[derive(Default)]
struct Head {
    verb: &'static str,
    /// Still to come: the SET of an UPDATE or ALTER, the rows of an INSERT,
    /// the statement a WITH is for, or who a GRANT is to.
    waiting: bool,
}

impl Head {
    fn new(tokens: &[Token], i: usize) -> Self {
        let verb = STATEMENT_STARTS.iter().find(|k| tokens[i].is(k));
        // BULK INSERT has no SELECT or EXEC to wait for
        let bulk = i > 0 && tokens[i - 1].is("BULK");
        Self {
            verb: verb.copied().unwrap_or(""),
            waiting: !bulk,
        }
    }

    /// Whether `word`, which could start a statement, belongs to this one.
    fn takes(&self, word: &str, tokens: &[Token], i: usize) -> bool {
        let prev = |words: &[&str]| i > 0 && words.iter().any(|w| tokens[i - 1].is(w));
        let next = |words: &[&str]| {
            let t = tokens.get(i + 1);
            t.is_some_and(|t| words.iter().any(|w| t.is(w)))
        };
        let open = |i: usize| tokens.get(i).is_some_and(|t| t.kind == Kind::Open);
        let waits = |verbs: &[&str]| self.waiting && verbs.contains(&self.verb);
        let defines = matches!(self.verb, "ALTER" | "CREATE");
        // the names of permissions
        if waits(&["GRANT", "DENY", "REVOKE"]) {
            return true;
        }
        match word {
            "SELECT" => {
                waits(&["INSERT", "WITH"]) || prev(&["UNION", "ALL", "EXCEPT", "INTERSECT"])
            }
            "EXEC" | "EXECUTE" => waits(&["INSERT"]),
            // UPDATE SET in a MERGE, ON DELETE SET NULL
            "SET" => waits(&["UPDATE", "ALTER"]) || prev(&["UPDATE", "DELETE"]),
            "INSERT" | "UPDATE" | "DELETE" => {
                waits(&["WITH"])
                    // WHEN MATCHED THEN UPDATE, CURSOR FOR ... FOR UPDATE
                    || prev(&["THEN", "FOR"])
                    // unlike the ON of SET NOCOUNT ON
                    || (defines && prev(&["ON"]) && next(&["CASCADE", "NO", "SET"]))
                    // security policies
                    || (defines && prev(&["AFTER", "BEFORE"]))
            }
            "MERGE" => {
                waits(&["WITH"]) || next(&["JOIN"]) || (self.verb == "ALTER" && next(&["RANGE"]))
            }
            // a hint or an option, unless it names a query
            "WITH" => {
                let named = tokens
                    .get(i + 1)
                    .is_some_and(|t| matches!(t.kind, Kind::Word | Kind::Quoted));
                let query = open(i + 2) || tokens.get(i + 2).is_some_and(|t| t.is("AS"));
                !(named && query)
            }
            // DROP TABLE IF EXISTS t
            "IF" => next(&["EXISTS"]) && !open(i + 2),
            "ALTER" => self.verb == "ALTER" && next(&["COLUMN"]),
            "DROP" => {
                let part = [
                    "COLUMN",
                    "CONSTRAINT",
                    "ENCRYPTION",
                    "FILE",
                    "MEMBER",
                    "PERIOD",
                ];
                self.verb == "ALTER" && (next(&part) || open(i + 1))
            }
            "GRANT" => prev(&["WITH"]),
            _ => false,
        }
    }

    /// Notes a word that turned out to be part of this statement.
    fn read(&mut self, t: &Token) {
        if !self.waiting {
            return;
        }
        let came: &[&str] = match self.verb {
            "UPDATE" | "ALTER" => &["SET"],
            "INSERT" => &["VALUES", "SELECT", "EXEC", "EXECUTE"],
            "GRANT" | "DENY" | "REVOKE" => &["TO", "FROM"],
            "WITH" => &["SELECT", "INSERT", "UPDATE", "DELETE", "MERGE"],
            _ => return,
        };
        if let Some(word) = came.iter().find(|w| t.is(w)) {
            if self.verb == "WITH" {
                self.verb = word;
            } else {
                self.waiting = false;
            }
        }
    }
}

/// Whether a statement creates or alters something with a body: a
/// procedure, function, trigger or view.
fn defines_routine(tokens: &[Token]) -> bool {
    let is = |i: usize, w: &str| tokens.get(i).is_some_and(|t: &Token| t.is(w));
    let what = if is(0, "CREATE") && is(1, "OR") && is(2, "ALTER") {
        3
    } else if is(0, "CREATE") || is(0, "ALTER") {
        1
    } else {
        return false;
    };
    ["PROC", "PROCEDURE", "FUNCTION", "TRIGGER", "VIEW"]
        .iter()
        .any(|w| is(what, w))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    /// A string or a quoted name.
    Quoted,
    Open,
    Close,
    /// `;`
    End,
    Other,
}

struct Token<'a> {
    kind: Kind,
    text: &'a str,
    start: usize,
}

impl Token<'_> {
    fn is(&self, word: &str) -> bool {
        self.kind == Kind::Word && self.text.eq_ignore_ascii_case(word)
    }

    fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

/// Whether token `i` is part of a longer name, as in `dbo.update`.
fn after_dot(tokens: &[Token], i: usize) -> bool {
    i > 0 && tokens[i - 1].text == "."
}

/// Everything in a batch but blanks and comments.
fn tokens(sql: &str) -> Vec<Token<'_>> {
    let b = sql.as_bytes();
    let run = |i: usize, f: fn(u8) -> bool| {
        let len = b[i..].iter().position(|&c| !f(c));
        len.map_or(b.len(), |n| i + n)
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let start = i;
        let c = b[i];
        let kind = match c {
            _ if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'-' if b.get(i + 1) == Some(&b'-') => {
                i = line_end(b, i);
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                // these nest
                let mut depth = 1;
                i += 2;
                while i < b.len() && depth > 0 {
                    match &b[i..] {
                        [b'/', b'*', ..] => (depth, i) = (depth + 1, i + 2),
                        [b'*', b'/', ..] => (depth, i) = (depth - 1, i + 2),
                        _ => i += 1,
                    }
                }
                continue;
            }
            b'\'' | b'"' | b'[' => {
                let close = if c == b'[' { b']' } else { c };
                i += 1;
                while i < b.len() {
                    if b[i] != close {
                        i += 1;
                    } else if b.get(i + 1) == Some(&close) {
                        // doubled closer is an escaped one
                        i += 2;
                    } else {
                        break;
                    }
                }
                i = (i + 1).min(b.len());
                Kind::Quoted
            }
            b'(' | b')' | b';' => {
                i += 1;
                match c {
                    b'(' => Kind::Open,
                    b')' => Kind::Close,
                    _ => Kind::End,
                }
            }
            b'0'..=b'9' => {
                i = run(i, |c| c.is_ascii_digit() || c == b'.');
                Kind::Other
            }
            _ if is_word(c) => {
                i = run(i, is_word);
                Kind::Word
            }
            _ => {
                i += 1;
                Kind::Other
            }
        };
        out.push(Token {
            kind,
            text: &sql[start..i],
            start,
        });
    }
    out
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'@' | b'#' | b'$') || c >= 0x80
}

fn line_end(b: &[u8], i: usize) -> usize {
    b[i..]
        .iter()
        .position(|&c| c == b'\n')
        .map_or(b.len(), |p| i + p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(sql: &str) -> Vec<&str> {
        split(sql).into_iter().map(|s| s.text).collect()
    }

    #[test]
    fn splits_on_go_lines() {
        assert_eq!(
            texts("SELECT 1; SELECT 2\nGO\nSELECT 3\n  go  \n"),
            ["SELECT 1; SELECT 2", "SELECT 3"]
        );
        assert_eq!(texts("SELECT 1"), ["SELECT 1"]);
        assert_eq!(texts("GO\n\nGO\n"), Vec::<&str>::new());
        assert_eq!(
            texts("SELECT 1\r\nGO\r\nSELECT 2"),
            ["SELECT 1", "SELECT 2"]
        );
    }

    #[test]
    fn go_only_as_a_whole_line() {
        assert_eq!(texts("SELECT 1 GO SELECT 2"), ["SELECT 1 GO SELECT 2"]);
        assert_eq!(texts("SELECT 1\nGOTO x"), ["SELECT 1\nGOTO x"]);
        assert_eq!(
            texts("SELECT 1\nGO -- next\nSELECT 2"),
            ["SELECT 1", "SELECT 2"]
        );
    }

    #[test]
    fn repeats_with_a_count() {
        assert_eq!(
            texts("INSERT t DEFAULT VALUES\nGO 3"),
            ["INSERT t DEFAULT VALUES"; 3]
        );
        // not a count, so not a separator
        assert_eq!(texts("SELECT 1\nGO x"), ["SELECT 1\nGO x"]);
    }

    #[test]
    fn ignores_go_in_strings_and_comments() {
        let sql = "SELECT 'a\nGO\nb'\nGO\nSELECT [x\nGO\n]]y]\n/* /* \nGO\n */ \nGO\n */\nSELECT 2";
        assert_eq!(
            texts(sql),
            [
                "SELECT 'a\nGO\nb'",
                "SELECT [x\nGO\n]]y]\n/* /* \nGO\n */ \nGO\n */\nSELECT 2"
            ]
        );
        assert_eq!(
            texts("SELECT 'it''s'\nGO\nSELECT 2"),
            ["SELECT 'it''s'", "SELECT 2"]
        );
    }

    #[test]
    fn drops_comment_only_batches() {
        assert_eq!(texts("SELECT 1\nGO\n-- done\n"), ["SELECT 1"]);
        assert_eq!(texts("/* a */\nGO\n-- b"), Vec::<&str>::new());
    }

    #[test]
    fn records_start_lines() {
        let sql = "SELECT 1\nGO\n\n  SELECT\n'a\nb'\nGO\n-- c\nSELECT 3";
        let s = split(sql);
        let lines: Vec<u32> = s.iter().map(|s| s.line).collect();
        assert_eq!(lines, [1, 4, 8]);
        for st in &s {
            assert_eq!(&sql[st.start..st.start + st.text.len()], st.text);
        }
    }

    fn checked(sql: &str) -> Vec<&str> {
        split(sql)
            .iter()
            .flat_map(statements)
            .map(|s| s.text)
            .collect()
    }

    #[test]
    fn cuts_batches_at_statement_words_for_the_read_only_check() {
        assert_eq!(
            checked("SELECT 1 DROP TABLE t"),
            ["SELECT 1", "DROP TABLE t"]
        );
        assert_eq!(
            checked("SELECT a FROM t WHERE b IN (SELECT c FROM u)"),
            ["SELECT a FROM t WHERE b IN (", "SELECT c FROM u)"]
        );
        // not in strings, names or comments, nor as part of a longer name
        assert_eq!(
            checked("SELECT 'drop', [delete], set_id, @update /* exec */ FROM t"),
            ["SELECT 'drop', [delete], set_id, @update /* exec */ FROM t"]
        );
        assert_eq!(
            checked("SELECT 1\nGO\nUPDATE t SET a = 1"),
            ["SELECT 1", "UPDATE t", "SET a = 1"]
        );
        let s: Vec<_> = split("SELECT 1\nGO\nSELECT 2\nDELETE t")
            .iter()
            .flat_map(statements)
            .collect();
        assert_eq!(s.iter().map(|s| s.line).collect::<Vec<_>>(), [1, 3, 4]);
        for st in &s {
            assert_eq!(
                &"SELECT 1\nGO\nSELECT 2\nDELETE t"[st.start..st.start + st.text.len()],
                st.text
            );
        }
    }

    fn whole(sql: &str) -> Vec<&str> {
        split(sql)
            .iter()
            .flat_map(whole_statements)
            .map(|s| s.text)
            .collect()
    }

    #[test]
    fn whole_statements_need_no_semicolon() {
        for sql in [
            "SELECT 1; DELETE FROM t WHERE a = 1;",
            "SELECT 1 DELETE FROM t WHERE a = 1",
            "SELECT 1\n/* then /* the */ rest; */ DELETE FROM t WHERE a = 1 -- done",
        ] {
            assert_eq!(whole(sql), ["SELECT 1", "DELETE FROM t WHERE a = 1"]);
        }
        assert_eq!(
            whole("BEGIN TRAN\nUPDATE t SET a = 1\nCOMMIT"),
            ["BEGIN TRAN", "UPDATE t SET a = 1", "COMMIT"]
        );
        assert_eq!(
            whole("SET NOCOUNT ON DELETE t SET NOCOUNT OFF"),
            ["SET NOCOUNT ON", "DELETE t", "SET NOCOUNT OFF"]
        );
        assert_eq!(
            whole("IF @a = 1 BEGIN DELETE t END ELSE DROP TABLE t"),
            [
                "IF @a = 1",
                "BEGIN",
                "DELETE t",
                "END",
                "ELSE",
                "DROP TABLE t"
            ]
        );
        let sql = "-- first\nSELECT 'ก'\nGO\n\nSELECT 2;\nDELETE t";
        let s: Vec<_> = split(sql).iter().flat_map(whole_statements).collect();
        assert_eq!(s.iter().map(|s| s.line).collect::<Vec<_>>(), [2, 5, 6]);
        for s in &s {
            assert_eq!(&sql[s.start..s.start + s.text.len()], s.text);
        }
    }

    #[test]
    fn whole_statements_keep_their_clauses() {
        for sql in [
            "UPDATE t WITH (ROWLOCK) SET a = CASE b WHEN 1 THEN 2 ELSE 3 END WHERE c = 1",
            "DELETE FROM t WHERE a IN (SELECT b FROM u)",
            "INSERT INTO t (a) SELECT 1 UNION ALL SELECT 2",
            "INSERT t EXEC dbo.p",
            "WITH x AS (SELECT TOP 1 * FROM t) DELETE FROM x",
            "WITH [x] (a) AS (SELECT 1) UPDATE x SET a = 1 WHERE a = 2",
            "MERGE t USING s ON t.a = s.a WHEN MATCHED THEN UPDATE SET b = 1 \
             WHEN NOT MATCHED THEN INSERT (a) VALUES (1) \
             WHEN NOT MATCHED BY SOURCE THEN DELETE",
            "SELECT * FROM t INNER MERGE JOIN u ON t.a = u.a",
            "SELECT 'drop', [delete], dbo.[a].exec, @update FROM t",
            "DROP TABLE IF EXISTS t",
            "ALTER TABLE t ALTER COLUMN a int",
            "ALTER TABLE t DROP COLUMN a",
            "ALTER TABLE t ADD FOREIGN KEY (a) REFERENCES u (a) \
             ON DELETE SET NULL ON UPDATE CASCADE",
            "GRANT SELECT, INSERT, EXECUTE ON t TO u WITH GRANT OPTION",
            "DENY DELETE ON t TO u",
        ] {
            assert_eq!(whole(sql), [sql]);
        }
        // and end where the next one starts
        assert_eq!(
            whole("WITH x AS (SELECT 1 a) SELECT * FROM x INSERT t VALUES (1) EXEC p"),
            [
                "WITH x AS (SELECT 1 a) SELECT * FROM x",
                "INSERT t VALUES (1)",
                "EXEC p"
            ]
        );
        assert_eq!(
            whole("ALTER TABLE t ADD a int DROP TABLE u"),
            ["ALTER TABLE t ADD a int", "DROP TABLE u"]
        );
        assert_eq!(
            whole("DECLARE c CURSOR FOR SELECT a FROM t FOR UPDATE OF a OPEN c"),
            [
                "DECLARE c CURSOR FOR",
                "SELECT a FROM t FOR UPDATE OF a OPEN c"
            ]
        );
    }

    #[test]
    fn a_routine_is_one_whole_statement() {
        for sql in [
            "CREATE PROCEDURE p AS BEGIN DELETE FROM t; DROP TABLE t; END",
            "CREATE OR ALTER PROC p AS DELETE FROM t",
            "ALTER FUNCTION f() RETURNS int AS BEGIN DECLARE @a int; RETURN @a END",
            "CREATE TRIGGER g ON t AFTER INSERT, UPDATE AS IF UPDATE(a) DELETE FROM u",
        ] {
            assert_eq!(whole(sql), [sql]);
            assert_eq!(
                whole(&format!("-- new\n{sql};\nGO\nSELECT 1")),
                [sql, "SELECT 1"]
            );
        }
    }

    #[test]
    fn whole_statements_of_broken_input() {
        assert_eq!(whole("SELECT 'abc"), ["SELECT 'abc"]);
        assert_eq!(whole("SELECT [ก"), ["SELECT [ก"]);
        assert_eq!(whole("SELECT 1 /* open DELETE t"), ["SELECT 1"]);
        assert_eq!(whole("SELECT 1) DELETE t"), ["SELECT 1)", "DELETE t"]);
        assert_eq!(whole("/* nothing */ ;;"), [";;"; 0]);
    }

    #[test]
    fn handles_unterminated_input() {
        assert_eq!(texts("SELECT 'abc\nGO"), ["SELECT 'abc\nGO"]);
        assert_eq!(texts("SELECT 1 /* open\nGO"), ["SELECT 1 /* open\nGO"]);
        assert_eq!(
            texts("SELECT N'ข้อความ'\nGO\nSELECT 2"),
            ["SELECT N'ข้อความ'", "SELECT 2"]
        );
    }
}
