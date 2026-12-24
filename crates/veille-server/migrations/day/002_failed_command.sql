-- The view "symptom" looks for the failed command of each failed task. Without this index, it reads the whole trace
-- again for each task.
CREATE INDEX entry_failed_command ON entry (trace_id) WHERE kind = 3 AND flags & 128 AND status >= 500;

-- The failed outgoing request of an issue is looked for in the details of its entry. By trace alone, each issue would
-- read again those of the whole trace.
DROP INDEX detail_trace;
CREATE INDEX detail_entry ON detail (trace_id, entry_id);
