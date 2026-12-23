<?php

declare(strict_types=1);

use Veille\Masking\SqlMasker;
use Veille\Masking\Text;

// The examples follow the grammars of Laravel and of each engine.

const UNREADABLE = '[masked SQL]';

test('tables and columns stay, values go', function (string $driver, string $sql, string $expected) {
    expect(SqlMasker::mask($sql, $driver))->toEqual(new Text($expected));
})->with([
    ['mysql', 'select * from `users` where `email` = ? limit 1', 'select * from `users` where `email` = ? limit ?'],
    ['mysql', "select * from t where a = 'x\\'y' and b = \"it's\" # end", 'select * from t where a = ? and b = ?'],
    ['mysql', 'select `t1`.`col_2`, utf8mb4 from db1.t2 where x=0xFF or y = 1.5e-3 or z=-4', 'select `t1`.`col_2`, utf8mb4 from db1.t2 where x=? or y = ? or z=-?'],
    ['mysql', "select /*! STRAIGHT_JOIN */ json_unquote(json_extract(`o`, '$.\"a\"')) from `t`", 'select json_unquote(json_extract(`o`, ?)) from `t`'],
    ['mysql', 'select "a\\"b", c from `t`', 'select ?, c from `t`'],
    ['mysql', 'select `odd``name` from `t`', 'select ? from `t`'],
    ['pgsql', 'select * from "users" where "id" in (1, 2, 3) and "ok" = true', 'select * from "users" where "id" in (?) and "ok" = ?'],
    ['pgsql', 'insert into "a" ("x", "y") values (?, ?), (?, ?), (?, ?) returning "id"', 'insert into "a" ("x", "y") values (?) returning "id"'],
    ['pgsql', "select '1'::jsonb, \"m\"->>'k', \$1 from t where a = E'q\\'z' and b = 'C:\\'", 'select ?::jsonb, "m"->>?, ? from t where a = ? and b = ?'],
    ['pgsql', 'select $f$canary \' " $f$, $$x$$ /* a /* b */ secret */ from "t"', 'select ?, ? from "t"'],
    ['pgsql', "select * from t where at > now() - interval '3 days' -- secret", 'select * from t where at > now() - interval ?'],
    ['sqlite', 'select "u"."id" from "u" inner join "p" on "u"."id" = "p"."u_id" where "name" = "bob"', 'select "u"."id" from "u" inner join "p" on "u"."id" = "p"."u_id" where "name" = ?'],
    ['sqlite', 'insert into "u" ("name") values ("bob", datetime("now")) returning "id"', 'insert into "u" ("name") values (?, datetime(?)) returning "id"'],
    ['sqlite', 'select * from "u" where "name" in ("bob", "eve") and "id" in (select "id" from "v")', 'select * from "u" where "name" in (?) and "id" in (select "id" from "v")'],
    ['sqlite', 'select "bob"', 'select ?'],
    ['sqlite', 'select coalesce(name, "bob"), "a" || "bob" from "u"', 'select coalesce(name, ?), ? || ? from "u"'],
    ['sqlite', 'select case when "a" = 1 then "bob" else "eve" end from "u"', 'select case when "a" = ? then ? else ? end from "u"'],
    ['sqlite', 'select max("price") as "m", "id" from "u" where "id" between "a" and 3', 'select max("price") as "m", "id" from "u" where "id" between ? and ?'],
    ['sqlite', 'select [price 2] from [t]', 'select [price 2] from [t]'],
    ['pgsql', 'select $$canary', UNREADABLE],
    ['pgsql', 'select $été$ canary $été$, $A$ x $a$ canary $a$ y $A$', 'select ?, ?'],
    ['redshift', 'select $$ canary $$', UNREADABLE],
    // Between brackets, PostgreSQL writes values, and "#" does not open a comment.
    ['pgsql', "select array['bob', 'eve'], tags[12], \"a\"#>>'{b}' from t", 'select array[?, ?], tags[?], "a"#>>? from t'],
    ['sqlsrv', 'select [price 2] from [t]', 'select [price 2] from [t]'],
    ['sqlsrv', "select top 10 [id] from [users] where [name] = N'bob'", 'select top ? [id] from [users] where [name] = ?'],
    ['sqlsrv', 'select $action, [a] from [t] where [b] = $98765.43 and [c] > £-98765 and [d] < € 5', 'select $action, [a] from [t] where [b] = ? and [c] > ? and [d] < ?'],
    ['', 'select a from b where c = $98765.43', 'select a from b where c = ?'],
    ['', 'select a from b where c = "secret" and d = :name', 'select a from b where c = ? and d = ?'],
    ['', "select a from b where c = 'x\\' or d = 'secret'", UNREADABLE],
    ['mysql', "select a from b where c = 'secret", UNREADABLE],
    ['pgsql', 'select a /* secret', UNREADABLE],
    ['mysql', "SELECT  a,\n\tb FROM   café", 'SELECT a, b FROM café'],
    ['mysql', '   ', UNREADABLE],
    // The same text does not mean the same for two engines: the cached template depends on it.
    ['pgsql', 'select "name" from t', 'select "name" from t'],
    ['mysql', 'select "name" from t', 'select ? from t'],
]);

test('no value shows', function (string $driver, string $value) {
    foreach (["select id from orders where ref = $value", "select id from orders where a = 'x' and ref = $value"] as $sql) {
        $template = SqlMasker::mask($sql, $driver)->value;
        expect($template)->not->toContain(CANARY);
        expect($template)->toMatch('~^(\[masked SQL\]$|select id from orders where )~');
    }
})->with(function () {
    $canary = CANARY;
    $common = ["'$canary'", "' '' $canary'", ":$canary", "/* $canary */ ?", "? -- $canary", "'$canary"];
    $forms = [
        'mysql' => [...$common, "\"$canary\"", "'\\' $canary'", "\"\\\" $canary\"", "? # $canary", "_utf8'$canary'"],
        'pgsql' => [...$common, "E'\\' $canary'", "\$\$$canary\$\$", "\$a\$ \$\$ $canary\$a\$", "/* /* */ $canary */ ?", "U&'$canary'"],
        'sqlite' => [...$common, "\"$canary\""],
        'sqlsrv' => [...$common, "N'$canary'"],
        '' => [...$common, "\"$canary\"", "'\\' $canary'", "? # $canary"],
    ];
    // Each engine gets the forms it accepts.
    foreach ($forms as $driver => $values) {
        foreach ($values as $value) {
            yield "$driver: $value" => [$driver, $value];
        }
    }
});

// A bulk insert keeps a single template, even beyond the limit that is read.
test('a bulk insert has a single template', function (int $rows, bool $truncated) {
    foreach (['(?, ?)', "('".CANARY."', 12)"] as $row) {
        $sql = 'insert into `logs` (`a`, `b`) values '.implode(', ', array_fill(0, $rows, $row));
        expect(SqlMasker::mask($sql, 'mysql'))->toEqual(new Text('insert into `logs` (`a`, `b`) values (?)', $truncated));
    }
})->with([[1, false], [7, false], [3000, true], [20_000, true]]);

test('a cut reveals no value', function (string $open) {
    foreach (range(SqlMasker::MAX_BYTES - 60, SqlMasker::MAX_BYTES + 5) as $size) {
        $sql = 'select id from t where a = ? '.str_repeat(' ', $size - 60)." and b = $open".CANARY;
        expect(SqlMasker::mask($sql.str_repeat('x', 100), 'mysql')->value)->not->toContain(CANARY);
    }
})->with(["'", '"', '/*', '--']);

test('a cut does not reveal the body of a PostgreSQL string', function (string $open, int $before) {
    $sql = 'select '.$open.CANARY.str_repeat('x', $before).str_repeat(' ', SqlMasker::MAX_BYTES).$open;
    expect(SqlMasker::mask($sql, 'pgsql'))->toEqual(new Text('select ?', truncated: true));
})->with([
    ['$$', SqlMasker::MAX_BYTES],
    ['$$', 200],
    ['$body$', SqlMasker::MAX_BYTES],
    ['$body$', 200],
]);
