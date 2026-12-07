ALTER TABLE login_challenges
    ADD CONSTRAINT login_challenge_hash_length CHECK (octet_length(code_hash) = 32),
    ADD CONSTRAINT login_challenge_attempt_limit CHECK (failed_attempts <= 5);
