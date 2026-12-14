use std::sync::Arc;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use parking_lot::{RwLock, Mutex, Condvar};
use crate::vm::value::Value;
use crate::vm::object::{ArrayObj, MapObj, StringObj};
use crate::vm::core::vm::{VM, OpResult, SharedContext};


const MAX_REQUEST_BODY_BYTES: usize = 10 * 1024 * 1024;
const BODY_TOO_LARGE_JSON: &str = "{\"error\":\"payload too large\"}";
const MALFORMED_BODY_JSON: &str = "{\"error\":\"malformed JSON body\"}";

const REQUEST_QUEUE_CAPACITY: usize = 256;
const SERVER_BUSY_JSON: &str = "{\"error\":\"server busy\"}";

pub fn resolve_max_body(v: &Value) -> Result<Option<usize>, ()> {
    if v.is_bool() {
        Ok(None)
    } else if v.is_int() {
        if v.as_i64() <= 0 {
            Err(())
        } else {
            Ok(Some(v.as_i64() as usize))
        }
    } else {
        Err(())
    }
}

pub fn resolve_workers(v: &Value) -> Result<u32, ()> {
    if v.is_bool() {
        Ok(1)
    } else if v.is_int() {
        let n = v.as_i64();
        if n >= 1 && n <= 256 {
            Ok(n as u32)
        } else {
            Err(())
        }
    } else {
        Err(())
    }
}


pub fn build_hooks_value(before: &[u32], route_hooks: &[(String, Vec<u32>)]) -> Value {
    if before.is_empty() && route_hooks.is_empty() {
        return Value::from_bool(false);
    }
    let func_array = |idxs: &[u32]| {
        Value::from_array(Arc::new(RwLock::new(ArrayObj::new(
            idxs.iter().map(|&f| Value::from_function(f)).collect(),
        ))))
    };
    let mut root: Vec<(Arc<String>, Value)> = Vec::new();
    if !before.is_empty() {
        root.push((Arc::new("before".to_string()), func_array(before)));
    }
    if !route_hooks.is_empty() {
        let mut entries: Vec<(Arc<String>, Value)> = Vec::new();
        for (key, hooks) in route_hooks {
            entries.push((Arc::new(key.clone()), func_array(hooks)));
        }
        let route_map = Value::from_map(Arc::new(RwLock::new(MapObj::new(
            entries.into_iter().map(|(k, v)| (Value::from_string(Arc::new(StringObj::new(k.as_bytes().to_vec()))), v)).collect(),
        ))));
        root.push((Arc::new("route".to_string()), route_map));
    }
    Value::from_map(Arc::new(RwLock::new(MapObj::new(
        root.into_iter().map(|(k, v)| (Value::from_string(Arc::new(StringObj::new(k.as_bytes().to_vec()))), v)).collect(),
    ))))
}

fn hook_func_index(v: &Value) -> Option<u32> {
    if !v.is_func() { return None; }
    Some(v.as_function_idx())
}

pub fn resolve_hooks(v: &Value) -> (Vec<u32>, HashMap<String, Vec<u32>>) {
    let mut before: Vec<u32> = Vec::new();
    let mut route: HashMap<String, Vec<u32>> = HashMap::new();
    if !v.is_map() {
        return (before, route);
    }
    let map_rc = v.as_map();
    let map = map_rc.read();
    for (k, val) in map.elements.iter() {
        match k.as_string_lossy().as_str() {
            "before" => {
                if val.is_array() {
                    let arr_rc = val.as_array();
                    let arr = arr_rc.read();
                    for item in arr.elements.iter() {
                        if let Some(idx) = hook_func_index(item) {
                            before.push(idx);
                        }
                    }
                }
            }
            "route" => {
                if val.is_map() {
                    let rm = val.as_map();
                    let route_map = rm.read();
                    for (rk, rv) in route_map.elements.iter() {
                        let mut idxs = Vec::new();
                        if rv.is_array() {
                            let arr_rc = rv.as_array();
                            let arr = arr_rc.read();
                            for item in arr.elements.iter() {
                                if let Some(idx) = hook_func_index(item) {
                                    idxs.push(idx);
                                }
                            }
                        }
                        route.insert(rk.as_string_lossy(), idxs);
                    }
                }
            }
            _ => {}
        }
    }
    (before, route)
}



struct RequestJob {
    req_arc: Arc<std::sync::Mutex<Option<tiny_http::Request>>>,
    routes: Value,
}

impl Drop for RequestJob {
    fn drop(&mut self) {
        if self.routes.is_ptr() {
            unsafe { self.routes.dec_ref(); }
        }
    }
}

struct RequestPipeline {
    vm: Arc<VM>,
    ctx_base: SharedContext,
    before_hooks: Arc<Vec<Arc<crate::vm::opcode::Chunk>>>,
    route_hook_chunks: Arc<HashMap<String, Vec<Arc<crate::vm::opcode::Chunk>>>>,
    max_request_body_bytes: usize,
}


struct RequestQueue {
    inner: Mutex<QueueState>,
    signal: Condvar,
    capacity: usize,
}

struct QueueState {
    jobs: VecDeque<RequestJob>,
    closed: bool,
}

impl RequestQueue {
    fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(QueueState { jobs: VecDeque::new(), closed: false }),
            signal: Condvar::new(),
            capacity,
        }
    }

    fn try_push(&self, job: RequestJob) -> bool {
        let mut q = self.inner.lock();
        if q.closed || crate::runtime::shutdown::is_requested() || q.jobs.len() >= self.capacity {
            return false;
        }
        q.jobs.push_back(job);
        drop(q);
        self.signal.notify_one();
        true
    }

    fn close(&self) {
        self.inner.lock().closed = true;
        self.signal.notify_all();
    }

    fn pop_or_shutdown(&self) -> Option<RequestJob> {
        let mut q = self.inner.lock();
        loop {
            if crate::vm::core::executor::SHUTDOWN.load(std::sync::atomic::Ordering::Relaxed) {
                q.jobs.clear();
                return None;
            }
            if let Some(job) = q.jobs.pop_front() {
                return Some(job);
            }
            if q.closed {
                return None;
            }
            self.signal.wait_for(&mut q, std::time::Duration::from_millis(200));
        }
    }
}


pub fn serve_impl(
    _func_idx: u32,
    port: u16,
    host: String,
    max_body: Option<usize>,
    workers: u32,
    routes: Value,
    hooks: Value,
    ctx: &SharedContext,
    vm_arc: &Arc<VM>,
) -> OpResult {
    let _server_scope = crate::runtime::shutdown::server_scope();
    if crate::runtime::shutdown::is_requested() {
        return OpResult::Continue;
    }
    let max_request_body_bytes = max_body.unwrap_or(MAX_REQUEST_BODY_BYTES);
    let addr = format!("{}:{}", host, port);

    let (before_hook_idxs, route_hook_idxs) = resolve_hooks(&hooks);
    let before_hooks: Vec<Arc<crate::vm::opcode::Chunk>> = before_hook_idxs.iter()
        .filter_map(|idx| ctx.functions.get(*idx as usize).cloned())
        .collect();
    let mut route_hook_chunks: HashMap<String, Vec<Arc<crate::vm::opcode::Chunk>>> = HashMap::new();
    for (key, idxs) in &route_hook_idxs {
        let chunks: Vec<Arc<crate::vm::opcode::Chunk>> = idxs.iter()
            .filter_map(|idx| ctx.functions.get(*idx as usize).cloned())
            .collect();
        route_hook_chunks.insert(key.clone(), chunks);
    }

    let _ = std::io::stdout().flush();
    let server = match tiny_http::Server::http(&addr) {
        Ok(s) => {

            let _ = std::io::stdout().flush();
            s
        },
        Err(e) => {
            crate::vm::core::executor::Executor::raise_runtime_fatal_active(format!("failed to bind {}: {}", addr, e), 0);
            let _ = std::io::stdout().flush();
            return OpResult::Halt;
        }
    };

    let pipeline = Arc::new(RequestPipeline {
        vm: vm_arc.clone(),
        ctx_base: ctx.clone(),
        before_hooks: Arc::new(before_hooks),
        route_hook_chunks: Arc::new(route_hook_chunks),
        max_request_body_bytes,
    });

    let queue = Arc::new(RequestQueue::new(REQUEST_QUEUE_CAPACITY));
    let mut handles = Vec::with_capacity(workers as usize);
    for i in 0..workers {
        let queue = queue.clone();
        let pipeline = pipeline.clone();
        handles.push(
            std::thread::Builder::new()
                .name(format!("xcx-http-worker-{}", i + 1))
                .stack_size(1024 * 1024)
                .spawn(move || {
                    while let Some(job) = queue.pop_or_shutdown() {
                        process_request(job, &pipeline);
                    }
                })
                .expect("spawn http worker"),
        );
    }

    loop {
        if crate::runtime::shutdown::is_requested() {
            break;
        }
        let request = match server.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(Some(req)) => req,
            Ok(None) => continue,
            Err(_) => break,
        };
        if request.body_length().is_some_and(|len| len > max_request_body_bytes) {
            let response = tiny_http::Response::from_string(BODY_TOO_LARGE_JSON)
                .with_status_code(tiny_http::StatusCode(413));
            let _ = request.respond(response);
            continue;
        }
        let req_arc = Arc::new(std::sync::Mutex::new(Some(request)));
        let job_routes = routes;
        if job_routes.is_ptr() { unsafe { job_routes.inc_ref(); } }
        if !queue.try_push(RequestJob { req_arc: req_arc.clone(), routes: job_routes }) {
            if let Some(req) = req_arc.lock().unwrap().take() {
                let response = tiny_http::Response::from_string(SERVER_BUSY_JSON)
                    .with_status_code(tiny_http::StatusCode(503))
                    .with_header(tiny_http::Header::from_bytes(&b"Retry-After"[..], &b"1"[..]).unwrap());
                let _ = req.respond(response);
            }
        }
    }
    drop(server);
    queue.close();
    let mut worker_failed = false;
    for handle in handles {
        if handle.join().is_err() {
            worker_failed = true;
        }
    }
    if worker_failed {
        crate::vm::core::executor::Executor::raise_runtime_fatal_active(
            "HTTP worker failed during shutdown".to_string(), 0);
        return OpResult::Halt;
    }
    OpResult::Continue
}

fn process_request(job: RequestJob, p: &RequestPipeline) {
    let req_arc = job.req_arc.clone();
    let routes = job.routes;
    let req_arc_for_lookup = req_arc.clone();
    let ctx_sub = p.ctx_base.clone();

    let mut handler_chunk: Option<Arc<crate::vm::opcode::Chunk>> = None;
    let route_key = {
        let guard = req_arc_for_lookup.lock().unwrap();
        if let Some(req) = guard.as_ref() {
            let url_str = req.url().to_string();
            let url_parts: Vec<&str> = url_str.split('?').collect();
            let raw = format!("{} {}", req.method(), url_parts[0]);
            raw.split_whitespace().collect::<Vec<&str>>().join(" ")
        } else { String::new() }
    };

    let mut matched_val: Option<Value> = None;
    let mut matched_route_key = String::new();

    if routes.is_map() {
        let map_rc = routes.as_map();
        let map = map_rc.read();
        for (k, v) in map.elements.iter() {
            let k_str: String = k.to_string().split_whitespace().collect::<Vec<&str>>().join(" ");
            let is_match = if k_str == route_key {
                true
            } else if k_str == "*" {
                true
            } else if k_str.ends_with('*') {
                let prefix = k_str[..k_str.len() - 1].trim();
                route_key.starts_with(prefix)
            } else {
                false
            };
            if is_match {
                matched_val = Some(*v);
                matched_route_key = k_str;
                break;
            }
        }
    } else if routes.is_array() {
        let arr_rc = routes.as_array();
        let arr = arr_rc.read();
        'outer: for item in arr.elements.iter() {
            if item.is_map() {
                let map_rc = item.as_map();
                let map = map_rc.read();
                for (k, v) in map.elements.iter() {
                    let k_str: String = k.to_string().split_whitespace().collect::<Vec<&str>>().join(" ");
                    let is_match = if k_str == route_key {
                        true
                    } else if k_str == "*" {
                        true
                    } else if k_str.ends_with('*') {
                        let prefix = k_str[..k_str.len() - 1].trim();
                        route_key.starts_with(prefix)
                    } else {
                        false
                    };
                    if is_match {
                        matched_val = Some(*v);
                        matched_route_key = k_str;
                        break 'outer;
                    }
                }
            }
        }
    }

    if let Some(v) = matched_val {
        if v.is_func() {
            let idx = v.as_function_idx();
            handler_chunk = Some(ctx_sub.functions[idx as usize].clone());
        } else if v.is_fiber() {
            let fiber_lock = v.as_fiber();
            let fiber = fiber_lock.read();
            handler_chunk = Some(ctx_sub.functions[fiber.func_id].clone());
        }
    }

    if let Some(chunk) = handler_chunk {
        let mut req_guard = req_arc.lock().unwrap();
        let req_obj = if let Some(req) = req_guard.as_mut() {
            let mut headers_obj = Vec::new();
            for header in req.headers() {
                headers_obj.push((std::sync::Arc::new(header.field.to_string().to_lowercase()), crate::vm::object::JsonVal::String(Arc::new(crate::vm::object::StringObj::new(header.value.to_string().into_bytes())))));
            }
            let mut body_bytes = Vec::new();
            {

                let mut limited = (&mut *req.as_reader()).take((p.max_request_body_bytes + 1) as u64);
                let _ = limited.read_to_end(&mut body_bytes);
            }
            if body_bytes.len() > p.max_request_body_bytes {
                drop(req_guard);
                let mut guard = req_arc.lock().unwrap();
                if let Some(req) = guard.take() {
                    let response = tiny_http::Response::from_string(BODY_TOO_LARGE_JSON)
                        .with_status_code(tiny_http::StatusCode(413));
                    let _ = req.respond(response);
                }
                return;
            }
            let body_str = String::from_utf8_lossy(&body_bytes).into_owned();
            let content_type_json = headers_obj.iter().any(|(k, v)| {
                if k.as_str() != "content-type" {
                    return false;
                }
                match v {
                    crate::vm::object::JsonVal::String(s) => String::from_utf8_lossy(&s.data)
                        .to_lowercase()
                        .contains("application/json"),
                    _ => false,
                }
            });
            let mut body_val = crate::vm::object::JsonVal::String(Arc::new(crate::vm::object::StringObj::new(Vec::new())));
            if !body_str.is_empty() {
                match serde_json::from_str::<serde_json::Value>(&body_str) {
                    Ok(json_body) => {
                        body_val = crate::vm::object::JsonVal::from_serde(json_body);
                    }
                    Err(_) => {
                        if content_type_json {
                            drop(req_guard);
                            let mut guard = req_arc.lock().unwrap();
                            if let Some(req) = guard.take() {
                                let response = tiny_http::Response::from_string(MALFORMED_BODY_JSON)
                                    .with_status_code(tiny_http::StatusCode(400));
                                let _ = req.respond(response);
                            }
                            return;
                        }
                        body_val = crate::vm::object::JsonVal::String(Arc::new(crate::vm::object::StringObj::new(body_str.into_bytes())));
                    }
                }
            }

            let url_str = req.url().to_string();
            let url_parts: Vec<&str> = url_str.split('?').collect();
            let path_only = url_parts[0].to_string();

            let mut query_obj = Vec::new();
            if url_parts.len() > 1 {
                for pair in url_parts[1].split('&') {
                    let kv: Vec<&str> = pair.split('=').collect();
                    if kv.len() == 2 {
                        let k = percent_decode(kv[0]);
                        let v = percent_decode(kv[1]);
                        query_obj.push((std::sync::Arc::new(k), crate::vm::object::JsonVal::String(Arc::new(crate::vm::object::StringObj::new(v.into_bytes())))));
                    } else if kv.len() == 1 {
                        let k = percent_decode(kv[0]);
                        query_obj.push((std::sync::Arc::new(k), crate::vm::object::JsonVal::String(Arc::new(crate::vm::object::StringObj::new(Vec::new())))));
                    }
                }
            }

            let client_ip = req.remote_addr()
                .map(|addr| addr.ip().to_string())
                .unwrap_or_else(|| "127.0.0.1".to_string());

            let mut obj = Vec::new();
            obj.push((std::sync::Arc::new("method".to_string()), crate::vm::object::JsonVal::String(Arc::new(crate::vm::object::StringObj::new(req.method().to_string().into_bytes())))));
            obj.push((std::sync::Arc::new("path".to_string()), crate::vm::object::JsonVal::String(Arc::new(crate::vm::object::StringObj::new(path_only.into_bytes())))));
            obj.push((std::sync::Arc::new("query".to_string()), crate::vm::object::JsonVal::Object(Arc::new(parking_lot::RwLock::new(query_obj)))));
            obj.push((std::sync::Arc::new("headers".to_string()), crate::vm::object::JsonVal::Object(Arc::new(parking_lot::RwLock::new(headers_obj)))));
            obj.push((std::sync::Arc::new("body".to_string()), body_val));
            obj.push((std::sync::Arc::new("ip".to_string()), crate::vm::object::JsonVal::String(Arc::new(crate::vm::object::StringObj::new(client_ip.into_bytes())))));

            Value::from_json(Arc::new(crate::vm::object::JsonObj::new(crate::vm::object::JsonVal::Object(Arc::new(parking_lot::RwLock::new(obj))))))
        } else { Value::from_bool(false) };
        drop(req_guard);

        let hooks_ctx_base = ctx_sub.clone();
        let mut thread_ctx = ctx_sub;
        let req_arc_for_fallback = req_arc.clone();
        thread_ctx.http_req = Some(req_arc.clone());

        let _request_scope = crate::vm::core::vm::RequestExecutionScope::enter();

        let session = std::cell::RefCell::new(crate::vm::core::vm::ExecutionSession::fork(&p.vm));
        let exec_run = |chunk: Arc<crate::vm::opcode::Chunk>, ctx: SharedContext, args: &[Value]| -> bool {
            match session.borrow_mut().run_with_outcome(chunk, ctx, args) {
                crate::vm::core::vm::ExecutionOutcome::Completed(result) => {
                    if let Some(value) = result { unsafe { value.dec_ref(); } }
                    false
                }
                crate::vm::core::vm::ExecutionOutcome::Halted => true,
            }
        };

        let run_hook_chain = |chunks: &[Arc<crate::vm::opcode::Chunk>]| -> bool {
            for hook_chunk in chunks {
                let mut hook_ctx = hooks_ctx_base.clone();
                hook_ctx.http_req = Some(req_arc.clone());
                let halted = exec_run(hook_chunk.clone(), hook_ctx, &[req_obj]);
                if halted || req_arc.lock().unwrap().is_none() || crate::vm::core::vm::take_request_fatal() {
                    return true;
                }
            }
            false
        };
        let mut stopped = run_hook_chain(&p.before_hooks);
        if !stopped {
            if let Some(route_chunks) = p.route_hook_chunks.get(&matched_route_key) {
                stopped = run_hook_chain(route_chunks);
            }
        }

        if !stopped {
            exec_run(chunk, thread_ctx, &[req_obj]);

            crate::vm::core::vm::take_request_fatal();
        }
        unsafe { req_obj.dec_ref(); }

        let mut fallback_guard = req_arc_for_fallback.lock().unwrap();
        if let Some(req) = fallback_guard.take() {
            let response = tiny_http::Response::from_string("Internal Server Error").with_status_code(500);
            let _ = req.respond(response);
        }
    } else {
        let mut guard = req_arc_for_lookup.lock().unwrap();
        if let Some(req) = guard.take() {
            let response = tiny_http::Response::from_string("Not Found").with_status_code(404);
            let _ = req.respond(response);
        }
    }

}

fn percent_decode(s: &str) -> String {
    let mut bytes = Vec::new();
    let chars = s.as_bytes().iter().copied().collect::<Vec<u8>>();
    let mut i = 0;
    while i < chars.len() {
        let b = chars[i];
        if b == b'%' && i + 2 < chars.len() {
            let h = chars[i + 1];
            let l = chars[i + 2];
            if let Ok(hex) = std::str::from_utf8(&[h, l]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        if b == b'+' {
            bytes.push(b' ');
        } else {
            bytes.push(b);
        }
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{RequestJob, RequestQueue};
    use crate::vm::value::Value;
    use std::sync::{Arc, Mutex};

    #[test]
    fn closed_queue_drains_admitted_jobs_and_rejects_new_jobs() {
        let queue = RequestQueue::new(2);
        let job = || RequestJob {
            req_arc: Arc::new(Mutex::new(None)),
            routes: Value::from_bool(false),
        };
        assert!(queue.try_push(job()));
        assert!(queue.try_push(job()));
        queue.close();
        assert!(!queue.try_push(job()));
        assert!(queue.pop_or_shutdown().is_some());
        assert!(queue.pop_or_shutdown().is_some());
        assert!(queue.pop_or_shutdown().is_none());
    }
}
