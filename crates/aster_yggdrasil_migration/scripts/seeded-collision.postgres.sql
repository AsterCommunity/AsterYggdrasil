-- MANIFEST §15 on PostgreSQL, for `check-seeded-adoption.sh … collision`: two case-only variants
-- of existing names, added to the restored pre-adoption dump.
INSERT INTO users (id, public_uuid, username, email, password_hash, role, status,
    session_version, email_verified_at, created_at, updated_at, must_change_password)
SELECT 17, md5('seeded-17'), 'bobbuilder', 'bob.lowercase@example.org', password_hash, role,
    status, session_version, email_verified_at, created_at, updated_at, must_change_password
FROM users WHERE id = 2;
INSERT INTO users (id, public_uuid, username, email, password_hash, role, status,
    session_version, email_verified_at, created_at, updated_at, must_change_password)
SELECT 18, md5('seeded-18'), 'Nina_caps', 'nina.mixedcase@example.org', password_hash, role,
    status, session_version, email_verified_at, created_at, updated_at, must_change_password
FROM users WHERE id = 5;
