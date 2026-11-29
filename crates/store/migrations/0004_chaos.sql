-- Milestone 07: the chaos triggers of an inbox. Upgrade behavior: existing inboxes get NULL,
-- which is chaos off, and nothing else about them changes.
--
-- JSON of the API's ChaosSettings: { mail_from, rcpt_to, auth }, each null or
-- { code, probability }. NULL when every trigger is off.
ALTER TABLE inboxes ADD COLUMN chaos TEXT;
