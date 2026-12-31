-- A question to the assistant is `running`, and then it ends, once. Whoever ends one says so only of a question that is
-- running (`crates/db/src/assistant/turns.rs`): its own task, its person, or the next server. This holds each of them to
-- it, and whoever comes later: how a question ended is never told in another way afterwards.
CREATE FUNCTION ai_turns_end_once() RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'a question that has ended stays as it ended'
        USING ERRCODE = 'check_violation', TABLE = 'ai_turns', CONSTRAINT = 'ai_turns_end_once';
END
$$;

CREATE TRIGGER ai_turns_end_once
    BEFORE UPDATE OF state, failure, resets_at, ended_at ON ai_turns
    FOR EACH ROW
    WHEN (OLD.state <> 'running'
          AND ROW(OLD.state, OLD.failure, OLD.resets_at, OLD.ended_at)
              IS DISTINCT FROM ROW(NEW.state, NEW.failure, NEW.resets_at, NEW.ended_at))
    EXECUTE FUNCTION ai_turns_end_once();
