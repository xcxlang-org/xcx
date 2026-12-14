use cranelift::prelude::{types, AbiParam, Signature, Type};
use cranelift_jit::JITModule;
use cranelift_module::Module;

trait Parameter {
    fn abi(pointer: Type) -> AbiParam;
}

macro_rules! parameters {
    ($($rust:ty => $ir:ident),+ $(,)?) => {
        $(impl Parameter for $rust {
            fn abi(_: Type) -> AbiParam {
                AbiParam::new(types::$ir)
            }
        })+
    };
}

parameters!(
    bool => I8, i8 => I8, u8 => I8,
    i32 => I32, u32 => I32,
    i64 => I64, u64 => I64, f64 => F64,
);

impl<T> Parameter for *mut T {
    fn abi(pointer: Type) -> AbiParam {
        AbiParam::new(pointer)
    }
}

impl<T> Parameter for *const T {
    fn abi(pointer: Type) -> AbiParam {
        AbiParam::new(pointer)
    }
}

trait Return {
    fn add_to(signature: &mut Signature, pointer: Type);
}

impl Return for () {
    fn add_to(_: &mut Signature, _: Type) {}
}

impl<T: Parameter> Return for T {
    fn add_to(signature: &mut Signature, pointer: Type) {
        signature.returns.push(T::abi(pointer));
    }
}

pub(crate) trait NativeFunction {
    fn signature(self, module: &JITModule) -> Signature;
}

macro_rules! native_functions {
    ($(($($arg:ident),*)),+ $(,)?) => {
        $(impl<R: Return, $($arg: Parameter),*> NativeFunction for unsafe extern "C" fn($($arg),*) -> R {
            fn signature(self, module: &JITModule) -> Signature {
                let pointer = module.target_config().pointer_type();
                let mut signature = module.make_signature();
                $(signature.params.push($arg::abi(pointer));)*
                R::add_to(&mut signature, pointer);
                signature
            }
        })+
    };
}

native_functions!(
    (), (A), (A, B), (A, B, C), (A, B, C, D), (A, B, C, D, E),
    (A, B, C, D, E, F), (A, B, C, D, E, F, G), (A, B, C, D, E, F, G, H),
    (A, B, C, D, E, F, G, H, I), (A, B, C, D, E, F, G, H, I, J, K, L, M, N),
);
