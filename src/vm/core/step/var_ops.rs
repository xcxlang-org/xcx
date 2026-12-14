use std::sync::Arc;

use crate::vm::core::vm::OpResult;
use crate::vm::opcode::OpCode;
use crate::vm::core::executor::Executor;
use crate::vm::value::Value;

impl Executor {
    pub(crate) fn handle_var_op(
        &mut self,
        op: OpCode,
        locals: &mut [Value],
    ) -> Option<OpResult> {
        match op {
            OpCode::GetVar { dst, idx } => {
                let val = unsafe { self.get_global_raw(idx as usize) };
                unsafe { val.assign_to(&mut locals[dst as usize]); }
            }
            OpCode::SetVar { idx, src } => {
                let val = locals[src as usize];
                unsafe { self.set_global_raw(idx as usize, val); }
            }
            OpCode::IncVar { idx } => {
                let idx = idx as usize;
                let val = unsafe { self.get_global_raw(idx) };
                let res = val.add(Value::from_i64(1));
                unsafe { self.set_global_raw(idx, res); }
            }
            OpCode::DecVar { idx } => {
                let idx = idx as usize;
                let val = unsafe { self.get_global_raw(idx) };
                let res = val.sub(Value::from_i64(1));
                unsafe { self.set_global_raw(idx, res); }
            }
            OpCode::StrAppendVar { var_idx, src } => {
                let rhs_val = locals[src as usize];
                let raw = unsafe { self.get_global_raw(var_idx as usize) };


                if raw.tag == crate::vm::value::nan_boxing::TAG_STR
                    && rhs_val.tag == crate::vm::value::nan_boxing::TAG_STR
                    && rhs_val.bits != raw.bits
                {
                    let ptr = raw.bits as *const crate::vm::object::StringObj;
                    let arc = unsafe { Arc::from_raw(ptr) };
                    if Arc::strong_count(&arc) <= 1 && Arc::weak_count(&arc) == 0 {
                        unsafe {
                            let obj_ptr = ptr as *mut crate::vm::object::StringObj;
                            (*obj_ptr).hash = None;
                            (*obj_ptr).data.extend_from_slice(
                                &(*(rhs_val.bits as *const crate::vm::object::StringObj)).data,
                            );
                        }
                        let bits = Arc::into_raw(arc) as u64;
                        let new_val = Value { bits, tag: crate::vm::value::nan_boxing::TAG_STR };
                        unsafe { self.set_global_raw(var_idx as usize, new_val); }
                        return Some(OpResult::Continue);
                    }
                    std::mem::forget(arc);
                }

                let rhs_bytes = if rhs_val.tag == crate::vm::value::nan_boxing::TAG_STR {
                    let arc = crate::vm::value::heap_object::as_string(&rhs_val);
                    arc.data.clone()
                } else {
                    rhs_val.to_string().into_bytes()
                };

                if raw.tag == crate::vm::value::nan_boxing::TAG_STR {
                    let ptr = raw.bits as *const crate::vm::object::StringObj;
                    let arc = unsafe { Arc::from_raw(ptr) };


                    let sc = Arc::strong_count(&arc);
                    let wc = Arc::weak_count(&arc);
                    if sc <= 1 && wc == 0 {
                        let obj_ptr = ptr as *mut crate::vm::object::StringObj;
                        unsafe {
                            (*obj_ptr).hash = None;
                            (*obj_ptr).data.extend_from_slice(&rhs_bytes);
                        }
                        let bits = Arc::into_raw(arc) as u64;
                        let new_val = Value { bits, tag: crate::vm::value::nan_boxing::TAG_STR };
                        unsafe { self.set_global_raw(var_idx as usize, new_val); }
                    } else {
                        let mut combined = Vec::with_capacity(arc.data.len() + rhs_bytes.len());
                        combined.extend_from_slice(&arc.data);
                        combined.extend_from_slice(&rhs_bytes);
                        std::mem::forget(arc);
                        let new_arc = Arc::new(crate::vm::object::StringObj::new(combined));
                        let new_val = crate::vm::value::heap_object::from_string(new_arc);
                        unsafe { self.set_global_raw(var_idx as usize, new_val); }

                        unsafe { new_val.dec_ref(); }
                    }
                } else {
                    let s1 = raw.to_string();
                    let suffix = String::from_utf8_lossy(&rhs_bytes).into_owned();
                    let combined = s1 + &suffix;
                    let new_val = Value::from_string(Arc::new(crate::vm::object::StringObj::new(combined.into_bytes())));
                    unsafe { self.set_global_raw(var_idx as usize, new_val); }
                    unsafe { new_val.dec_ref(); }
                }
            }
            OpCode::StrAppendLocal { local_idx, src } => {
                let rhs_val = locals[src as usize];
                let raw = locals[local_idx as usize];


                if raw.tag == crate::vm::value::nan_boxing::TAG_STR
                    && rhs_val.tag == crate::vm::value::nan_boxing::TAG_STR
                    && rhs_val.bits != raw.bits
                {
                    let ptr = raw.bits as *const crate::vm::object::StringObj;
                    let arc = unsafe { Arc::from_raw(ptr) };
                    if Arc::strong_count(&arc) <= 1 && Arc::weak_count(&arc) == 0 {
                        unsafe {
                            let obj_ptr = ptr as *mut crate::vm::object::StringObj;
                            (*obj_ptr).hash = None;
                            (*obj_ptr).data.extend_from_slice(
                                &(*(rhs_val.bits as *const crate::vm::object::StringObj)).data,
                            );
                        }
                        let bits = Arc::into_raw(arc) as u64;
                        locals[local_idx as usize] = Value { bits, tag: crate::vm::value::nan_boxing::TAG_STR };
                        return Some(OpResult::Continue);
                    }
                    std::mem::forget(arc);
                }

                let rhs_bytes = if rhs_val.tag == crate::vm::value::nan_boxing::TAG_STR {
                    let arc = crate::vm::value::heap_object::as_string(&rhs_val);
                    arc.data.clone()
                } else {
                    rhs_val.to_string().into_bytes()
                };

                let raw = locals[local_idx as usize];
                if raw.tag == crate::vm::value::nan_boxing::TAG_STR {
                    let ptr = raw.bits as *const crate::vm::object::StringObj;
                    let arc = unsafe { Arc::from_raw(ptr) };


                    let sc = Arc::strong_count(&arc);
                    let wc = Arc::weak_count(&arc);
                    if sc <= 1 && wc == 0 {
                        let obj_ptr = ptr as *mut crate::vm::object::StringObj;
                        unsafe {
                            (*obj_ptr).hash = None;
                            (*obj_ptr).data.extend_from_slice(&rhs_bytes);
                        }
                        let bits = Arc::into_raw(arc) as u64;
                        let new_val = Value { bits, tag: crate::vm::value::nan_boxing::TAG_STR };
                        locals[local_idx as usize] = new_val;
                    } else {
                        let mut combined = Vec::with_capacity(arc.data.len() + rhs_bytes.len());
                        combined.extend_from_slice(&arc.data);
                        combined.extend_from_slice(&rhs_bytes);
                        std::mem::forget(arc);
                        let new_arc = Arc::new(crate::vm::object::StringObj::new(combined));
                        let new_val = crate::vm::value::heap_object::from_string(new_arc);
                        unsafe { new_val.replace_at(&mut locals[local_idx as usize]); }
                    }
                } else {
                    let s1 = raw.to_string();
                    let suffix = String::from_utf8_lossy(&rhs_bytes).into_owned();
                    let combined = s1 + &suffix;
                    let new_val = Value::from_string(Arc::new(crate::vm::object::StringObj::new(combined.into_bytes())));
                    unsafe { new_val.replace_at(&mut locals[local_idx as usize]); }
                }
            }
            _ => return None,
        }
        Some(OpResult::Continue)
    }
}
