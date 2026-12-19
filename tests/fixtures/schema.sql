-- The parts of the Things 3 database schema that things-mcp reads.
--
-- The real tables have more columns; these are the ones the queries touch,
-- with the names and types Things gives them. Tests build their databases
-- from this file, so that no copy of a real Things database is needed.

CREATE TABLE Meta (
    "key"   TEXT PRIMARY KEY,
    "value" TEXT
);

CREATE TABLE TMSettings (
    "uuid"                         TEXT PRIMARY KEY,
    "uriSchemeAuthenticationToken" TEXT
);

CREATE TABLE TMArea (
    "uuid"    TEXT PRIMARY KEY,
    "title"   TEXT,
    "visible" INTEGER,
    "index"   INTEGER
);

CREATE TABLE TMTag (
    "uuid"     TEXT PRIMARY KEY,
    "title"    TEXT,
    "shortcut" TEXT,
    "parent"   TEXT,
    "index"    INTEGER
);

CREATE TABLE TMTask (
    "uuid"                      TEXT PRIMARY KEY,
    "creationDate"              REAL,     -- seconds since the Unix epoch, UTC
    "userModificationDate"      REAL,     -- seconds since the Unix epoch, UTC
    "type"                      INTEGER,  -- 0 to-do, 1 project, 2 heading
    "status"                    INTEGER,  -- 0 incomplete, 2 canceled, 3 completed
    "stopDate"                  REAL,     -- seconds since the Unix epoch, UTC
    "trashed"                   INTEGER,
    "title"                     TEXT,
    "notes"                     TEXT,
    "start"                     INTEGER,  -- 0 Inbox, 1 Anytime, 2 Someday
    "startDate"                 INTEGER,  -- YYYYYYYYYYYMMMMDDDDD0000000 in binary
    "reminderTime"              INTEGER,  -- hhhhhmmmmmm00000000000000000000 in binary
    "deadline"                  INTEGER,  -- as startDate
    "deadlineSuppressionDate"   INTEGER,  -- as startDate
    "index"                     INTEGER,
    "todayIndex"                INTEGER,
    "area"                      TEXT,
    "project"                   TEXT,
    "heading"                   TEXT,
    "rt1_recurrenceRule"        BLOB,     -- set on repeating templates only
    "rt1_nextInstanceStartDate" INTEGER   -- as startDate
);

CREATE TABLE TMTaskTag (
    "tasks" TEXT NOT NULL,
    "tags"  TEXT NOT NULL
);

CREATE TABLE TMAreaTag (
    "areas" TEXT NOT NULL,
    "tags"  TEXT NOT NULL
);

CREATE TABLE TMChecklistItem (
    "uuid"                 TEXT PRIMARY KEY,
    "userModificationDate" REAL,
    "creationDate"         REAL,
    "title"                TEXT,
    "status"               INTEGER,
    "stopDate"             REAL,
    "index"                INTEGER,
    "task"                 TEXT
);

INSERT INTO Meta ("key", "value") VALUES (
    'databaseVersion',
    '<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<integer>26</integer>
</plist>
'
);

INSERT INTO TMSettings ("uuid", "uriSchemeAuthenticationToken")
VALUES ('RhAzEf6qDxCD5PmnZVtBZR', 'test-auth-token');
