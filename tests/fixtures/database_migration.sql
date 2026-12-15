-- SQLite source fixture. Every current product/infrastructure table is nonempty.
-- {now} deliberately has a non-UTC offset. Snapshots compare timestamp instants.
INSERT INTO auth_sessions (id,user_id,current_refresh_jti,refresh_expires_at,created_at,last_seen_at) VALUES ('session',1,'refresh-jti','{now}','{now}','{now}');
INSERT INTO contact_verification_tokens (id,user_id,channel,purpose,target,token_hash,expires_at,consumed_at,created_at) VALUES (1,1,'email','password_reset','猫@example.test','consumed-1','{now}','{now}','{now}');
INSERT INTO contact_verification_tokens (id,user_id,channel,purpose,target,token_hash,expires_at,consumed_at,created_at) VALUES (2,1,'email','password_reset','猫@example.test','consumed-2','{now}','{now}','{now}');
INSERT INTO contact_verification_tokens (id,user_id,channel,purpose,target,token_hash,expires_at,created_at) VALUES (3,1,'email','password_reset','猫@example.test','active','{now}','{now}');
INSERT INTO user_invitations (id,email,token_hash,status,invited_by,expires_at,created_at,updated_at) VALUES (1,'invited@example.test','invitation-hash','pending',1,'{now}','{now}','{now}');
INSERT INTO external_auth_providers (id,"key",display_name,provider_kind,protocol,options,client_id,client_secret,scopes,enabled,auto_provision_enabled,auto_link_verified_email_enabled,require_email_verified,created_at,updated_at) VALUES (1,'github','迁移 GitHub','github','oauth2','{"unicode":"猫","null":null}','client-id','provider-secret-fixture','user:email',1,0,1,1,'{now}','{now}');
INSERT INTO external_auth_identities (id,user_id,provider_id,identity_namespace,subject,display_name_snapshot,created_at,updated_at) VALUES (1,1,1,'github','subject','猫','{now}','{now}');
INSERT INTO external_auth_login_flows (id,provider_id,state_hash,nonce,pkce_verifier,redirect_uri,created_at,expires_at) VALUES (1,1,'state-hash','nonce','pkce-verifier','https://example.test/callback','{now}','{now}');
INSERT INTO external_auth_email_verification_flows (id,provider_id,identity_namespace,subject,flow_token_hash,verification_token_hash,created_at,expires_at) VALUES (1,1,'github','subject','flow-hash','verification-hash','{now}','{now}');
INSERT INTO passkeys (id,user_id,credential_id,user_handle,credential,name,backup_eligible,backed_up,sign_count,created_at,updated_at) VALUES (1,1,'credential-id','handle','{"credential":"fixture"}','密钥',1,0,9223372036854775806,'{now}','{now}');
INSERT INTO user_operator_scopes (id,user_id,scope,created_at) VALUES (1,1,'com.astercosm.yggdrasil.permission.admin.texture_library','{now}');
INSERT INTO user_bans (id,user_id,scopes,status,reason,created_by_user_id,starts_at,created_at,updated_at) VALUES (1,1,'["com.astercosm.yggdrasil.capability.yggdrasil.join"]','active','原因',1,'{now}','{now}','{now}');
INSERT INTO user_ban_events (id,ban_id,actor_user_id,event_type,next_status,next_scopes,note,created_at) VALUES (1,1,1,'created','active','["com.astercosm.yggdrasil.capability.yggdrasil.join"]','历史','{now}');
INSERT INTO wardrobe_items (id,user_id,texture_id,display_name,created_at) VALUES (1,1,11,'迁移衣柜','{now}');
INSERT INTO texture_library_rounds (id,texture_id,origin,status,round_no,submitted_at,created_at,updated_at) VALUES (1,11,'user_submission','published',1,'{now}','{now}','{now}');
INSERT INTO minecraft_texture_reports (id,texture_id,round_id,reporter_user_id,reason,message,status,created_at,updated_at) VALUES (1,11,1,1,'other','测试举报','pending','{now}','{now}');
INSERT INTO yggdrasil_session_forward_servers (id,display_name,provider_kind,endpoint_kind,base_url,builtin,enabled,priority,weight,timeout_ms,texture_forward_enabled,created_at,updated_at) VALUES (1,'上游','remote','authlib_injector','https://upstream.example.test',0,1,10,1,3000,0,'{now}','{now}');
INSERT INTO system_config (id,"key",value,value_type,requires_restart,is_sensitive,source,visibility,namespace,category,description,updated_at,updated_by) VALUES (1,'fixture.secret','配置内容','string',0,1,'system','private','','fixture','描述','{now}',1);
INSERT INTO audit_logs (id,user_id,action,entity_type,entity_id,details,created_at) VALUES (1,1,'user_login','user',1,'{"message":"迁移审计"}','{now}');
INSERT INTO mail_outbox (id,template_code,to_address,to_name,payload_json,status,attempt_count,next_attempt_at,created_at,updated_at) VALUES (1,'register_activation','mail@example.test','猫','{"message":"邮件"}','pending',0,'{now}','{now}','{now}');
INSERT INTO runtime_leases (lease_id,owner_id,expires_at,last_renewed_at,created_at,updated_at) VALUES ('lease','owner','{now}','{now}','{now}','{now}');
INSERT INTO scheduled_tasks (task_id,namespace,task_name,display_name,next_run_at,created_at,updated_at) VALUES ('schedule','yggdrasil','maintenance','定时维护','{now}','{now}','{now}');
