//! The worker's plan, check, export, drafts and hard-no calls, against a mock
//! daemon that records every request. What is never sent matters as much as
//! what is: nothing here submits, schedules, publishes or approves a post.

include!("creator_plan_flow_parts/part1.rs");
include!("creator_plan_flow_parts/part2.rs");
