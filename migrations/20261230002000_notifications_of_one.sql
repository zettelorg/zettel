-- The newest notifications by one writer in the inbox of one person in a workspace. Whoever makes a
-- notification takes the writer's older ones from that inbox, beyond a number, in the same transaction.
CREATE INDEX notifications_of_one ON notifications (workspace_id, user_id, actor_id, id DESC);
