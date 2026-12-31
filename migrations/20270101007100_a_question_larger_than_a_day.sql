-- A question that needs more than its connection gives for a whole day: no other day has room for it, and neither has a
-- new conversation. Only a larger limit helps.
ALTER TABLE ai_turns
    DROP CONSTRAINT ai_turns_failure_check,
    ADD CONSTRAINT ai_turns_failure_check CHECK (failure IN
        ('not_reached', 'key_refused', 'no_credit', 'busy', 'model_unknown', 'too_long', 'bad_answer',
         'signed_out', 'switched_off', 'not_agreed', 'limit_too_small', 'other'));
