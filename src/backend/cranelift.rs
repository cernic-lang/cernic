use crate::aggregate::{ProjectionPath, ProjectionStep, Types};
use crate::native_layout::{Layout, layout};
use crate::{
    ir,
    semantic::Type,
    source::{Source, Span},
};
use cranelift_codegen::{
    ir::{self as cl, AbiParam, InstBuilder, Signature, UserFuncName, condcodes::IntCC, types},
    settings::{self, Configurable},
};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_module::{DataDescription, FuncId, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use std::collections::HashMap;

#[path = "advanced.rs"]
mod advanced;
fn machine_type(ty: Type) -> Option<cl::Type> {
    match ty {
        Type::Reference { .. } => Some(types::I64), // Supported native hosts are 64-bit.
        Type::I8 | Type::U8 => Some(types::I8),
        Type::I16 | Type::U16 => Some(types::I16),
        Type::I32 | Type::U32 | Type::Enum(_) | Type::EnumObservation(_) => Some(types::I32),
        Type::I64 | Type::U64 => Some(types::I64),
        Type::Bool => Some(types::I8),
        Type::Unit | Type::Struct(_) | Type::Array(_) | Type::EnumSelection(..) => None,
    }
}
fn signed(ty: Type) -> bool {
    ty.signed()
}
fn abi_parameter(ty: Type) -> Option<AbiParam> {
    let parameter = AbiParam::new(machine_type(ty)?);
    Some(if ty.integer().is_some_and(|i| i.bits() < 32) {
        if ty.signed() {
            parameter.sext()
        } else {
            parameter.uext()
        }
    } else {
        parameter
    })
}
fn components(ty: Type, structs: Types<'_>) -> Vec<Type> {
    if structs.has_payload(ty) {
        return vec![
            Type::U32;
            layout(ty, structs)
                .expect("validated enum layout")
                .offsets
                .len()
        ];
    }
    if ty.is_aggregate() {
        structs
            .children(ty)
            .into_iter()
            .flat_map(|t| components(t, structs))
            .collect()
    } else {
        vec![ty]
    }
}

fn pack_enum(
    b: &mut FunctionBuilder<'_>,
    variant: crate::enums::VariantId,
    values: &[Vec<Option<cl::Value>>],
    types: Types<'_>,
) -> Result<Vec<Option<cl::Value>>, String> {
    let (representation, offsets) = crate::native_layout::enum_layout(variant.nominal, types)?;
    let slot = b.create_sized_stack_slot(cl::StackSlotData::new(
        cl::StackSlotKind::ExplicitSlot,
        representation.size.max(1),
        representation.align_shift,
    ));
    let zero = b.ins().iconst(cl::types::I32, 0);
    for offset in &representation.offsets {
        b.ins().stack_store(cl::types::I64, zero, slot, *offset);
    }
    let tag = b.ins().iconst(cl::types::I32, variant.index as i64);
    b.ins().stack_store(cl::types::I64, tag, slot, 0);
    for (index, ((_, ty), values)) in variant
        .declaration(types)
        .unwrap()
        .fields
        .iter()
        .zip(values)
        .enumerate()
    {
        let child = layout(*ty, types)?;
        for (value, offset) in values.iter().zip(&child.offsets) {
            if let Some(value) = value {
                b.ins().stack_store(
                    cl::types::I64,
                    *value,
                    slot,
                    offsets[variant.index][index] + *offset,
                );
            }
        }
    }
    Ok(representation
        .offsets
        .iter()
        .map(|o| Some(b.ins().stack_load(cl::types::I64, cl::types::I32, slot, *o)))
        .collect())
}
fn signature(
    module: &ObjectModule,
    parameters: &[Type],
    result: Type,
    structs: Types<'_>,
) -> Signature {
    let mut sig = module.make_signature();
    if structs.is_compound(result) {
        sig.params
            .push(AbiParam::new(module.target_config().pointer_type()));
    }
    sig.params.extend(
        parameters
            .iter()
            .flat_map(|t| components(*t, structs))
            .filter_map(abi_parameter),
    );
    if !structs.is_compound(result) {
        sig.returns.extend(abi_parameter(result));
    }
    sig
}
struct Runtime {
    write: FuncId,
    stop: FuncId,
    process: Option<FuncId>,
}
fn import(
    module: &mut ObjectModule,
    name: &str,
    params: &[cl::Type],
    results: &[cl::Type],
) -> Result<FuncId, String> {
    let mut sig = module.make_signature();
    sig.params.extend(params.iter().copied().map(AbiParam::new));
    sig.returns
        .extend(results.iter().copied().map(AbiParam::new));
    module
        .declare_function(name, Linkage::Import, &sig)
        .map_err(|e| e.to_string())
}
fn runtime(module: &mut ObjectModule) -> Result<Runtime, String> {
    let ptr = module.target_config().pointer_type();
    if cfg!(windows) {
        Ok(Runtime {
            write: import(
                module,
                "_write",
                &[types::I32, ptr, types::I32],
                &[types::I32],
            )?,
            process: Some(import(module, "GetCurrentProcess", &[], &[ptr])?),
            stop: import(
                module,
                "TerminateProcess",
                &[ptr, types::I32],
                &[types::I32],
            )?,
        })
    } else {
        Ok(Runtime {
            write: import(module, "write", &[types::I32, ptr, ptr], &[ptr])?,
            process: None,
            stop: import(module, "abort", &[], &[])?,
        })
    }
}
fn panic_if(
    b: &mut FunctionBuilder<'_>,
    module: &mut ObjectModule,
    runtime: &Runtime,
    condition: cl::Value,
    source: &Source,
    span: Span,
    message: &str,
) -> Result<(), String> {
    let fail = b.create_block();
    let next = b.create_block();
    b.ins().brif(condition, fail, &[], next, &[]);
    b.switch_to_block(fail);
    b.set_cold_block(fail);
    let prefix = source.text.get(..span.start).unwrap_or("");
    let line = prefix.bytes().filter(|c| *c == b'\n').count() + 1;
    let column = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    let text = format!(
        "Cernic panic: {message}\n --> {}:{line}:{column}\n",
        source.name
    );
    let data_id = module
        .declare_anonymous_data(false, false)
        .map_err(|e| e.to_string())?;
    let mut data = DataDescription::new();
    data.define(text.as_bytes().into());
    module
        .define_data(data_id, &data)
        .map_err(|e| e.to_string())?;
    let global = module.declare_data_in_func(data_id, b.func);
    let ptr_ty = module.target_config().pointer_type();
    let ptr = b.ins().symbol_value(ptr_ty, global);
    let fd = b.ins().iconst(types::I32, 2);
    let len = b.ins().iconst(
        if cfg!(windows) { types::I32 } else { ptr_ty },
        text.len() as i64,
    );
    let write = module.declare_func_in_func(runtime.write, b.func);
    b.ins().call(write, &[fd, ptr, len]);
    let stop = module.declare_func_in_func(runtime.stop, b.func);
    if let Some(process) = runtime.process {
        let get = module.declare_func_in_func(process, b.func);
        let call = b.ins().call(get, &[]);
        let handle = b.inst_results(call)[0];
        // Explicit process termination, no unwinding or C runtime abort dialog.
        let code = b.ins().iconst(types::I32, 0xE043434E);
        b.ins().call(stop, &[handle, code]);
    } else {
        b.ins().call(stop, &[]);
    }
    // Defensive non-return fallback if an external termination routine returns.
    b.ins()
        .trap(cl::TrapCode::user(1).expect("nonzero user trap code"));
    b.switch_to_block(next);
    Ok(())
}

pub fn object(
    program: &ir::ValidatedProgram,
    source: &Source,
    entry: Option<usize>,
) -> Result<Vec<u8>, String> {
    super::host()?;
    let mut flags = settings::builder();
    flags.set("is_pic", "true").map_err(|e| e.to_string())?;
    flags.set("opt_level", "none").map_err(|e| e.to_string())?;
    flags
        .set("enable_verifier", "true")
        .map_err(|e| e.to_string())?;
    let isa = cranelift_native::builder()
        .map_err(str::to_owned)?
        .finish(settings::Flags::new(flags))
        .map_err(|e| e.to_string())?;
    let object = ObjectBuilder::new(isa, "cernic", cranelift_module::default_libcall_names())
        .map_err(|e| e.to_string())?;
    let mut module = ObjectModule::new(object);
    let runtime = runtime(&mut module)?;
    let mut static_ids = Vec::new();
    let mut static_bytes = 0;
    for storage in &program.program().statics {
        let (bytes, alignment) = crate::static_data::encode(
            storage,
            program.program().types(),
            &mut static_bytes,
            module.isa().endianness() == cl::Endianness::Little,
        )?;
        let id = module
            .declare_data(
                &format!("__cernic_static_{}", storage.id.0),
                Linkage::Local,
                false,
                false,
            )
            .map_err(|e| e.to_string())?;
        let mut data = DataDescription::new();
        data.define(bytes.into_boxed_slice());
        data.set_align(alignment);
        module.define_data(id, &data).map_err(|e| e.to_string())?;
        static_ids.push(id);
    }
    let mut ids = Vec::new();
    for (id, f) in program.program().functions.iter().enumerate() {
        let sig = signature(&module, &f.parameters, f.result, program.program().types());
        ids.push(
            module
                .declare_function(&format!("__cernic_fn_{id}"), Linkage::Local, &sig)
                .map_err(|e| e.to_string())?,
        );
    }
    for (index, function) in program.program().functions.iter().enumerate() {
        lower_function(
            &mut module,
            &runtime,
            &Symbols {
                functions: &ids,
                data: &static_ids,
                storage: &program.program().statics,
            },
            ids[index],
            function,
            source,
            program.program().types(),
        )?;
    }
    if let Some(entry) = entry {
        if super::executable_entry(program)? != entry {
            return Err("backend implementation error: inconsistent entry identity".into());
        }
        let sig = signature(
            &module,
            &[],
            Type::I32,
            Types {
                structs: &[],
                arrays: &[],
            },
        );
        let wrapper = module
            .declare_function("main", Linkage::Export, &sig)
            .map_err(|e| e.to_string())?;
        let mut ctx = module.make_context();
        ctx.func.signature = sig;
        ctx.func.name = UserFuncName::user(0, wrapper.as_u32());
        let mut frontend = FunctionBuilderContext::new();
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut frontend);
        let block = b.create_block();
        b.switch_to_block(block);
        let target = module.declare_func_in_func(ids[entry], b.func);
        let call = b.ins().call(target, &[]);
        let result = if program.program().functions[entry].result == Type::Unit {
            b.ins().iconst(types::I32, 0)
        } else {
            b.inst_results(call)[0]
        };
        b.ins().return_(&[result]);
        b.seal_all_blocks();
        b.finalize(module.target_config());
        cranelift_codegen::verify_function(&ctx.func, module.isa())
            .map_err(|e| format!("backend verification defect in entry wrapper: {e}"))?;
        module
            .define_function(wrapper, &mut ctx)
            .map_err(|e| format!("backend compilation failed: {e}"))?;
    }
    module
        .finish()
        .emit()
        .map_err(|e| format!("object emission failed: {e}"))
}

// Internal addressable layout, independent of the aggregate return scratch ABI.
fn projection(
    mut ty: Type,
    path: ProjectionPath,
    structs: Types<'_>,
    layouts: &[Layout],
) -> (i32, usize) {
    let mut offset = 0i32;
    let mut component = 0usize;
    for step in path.as_slice() {
        let (relative, start, next) = match (*step, ty) {
            (ProjectionStep::Field(field), Type::Struct(s)) => (
                layouts[s].field_offsets[field],
                layouts[s].starts[field],
                structs.structs[s].fields[field].1,
            ),
            (ProjectionStep::Index(index), Type::Array(a)) => {
                let element = structs.arrays[a].element;
                let child = layout(element, structs).expect("validated layout budget");
                let offset = index
                    .checked_mul(child.size as usize)
                    .and_then(|n| i32::try_from(n).ok())
                    .expect("validated array layout budget");
                (
                    offset,
                    index
                        .checked_mul(child.offsets.len())
                        .expect("validated component budget"),
                    element,
                )
            }
            _ => unreachable!("validated typed projection"),
        };
        offset = offset
            .checked_add(relative)
            .expect("validated layout budget");
        component = component
            .checked_add(start)
            .expect("validated component budget");
        ty = next;
    }
    (offset, component)
}
fn read_fields(
    b: &mut FunctionBuilder<'_>,
    slot: Option<cl::StackSlot>,
    layout: &Layout,
    vars: &[Option<cranelift_frontend::Variable>],
    types: &[Type],
) -> Vec<Option<cl::Value>> {
    types
        .iter()
        .enumerate()
        .map(|(i, t)| {
            machine_type(*t).map(|ty| {
                if let Some(slot) = slot {
                    b.ins().stack_load(types::I64, ty, slot, layout.offsets[i])
                } else {
                    b.use_var(vars[i].unwrap())
                }
            })
        })
        .collect()
}

// A conditional effect refers to exactly one place's cleanup state. No raw
// flag identity or arbitrary flag mutation is exposed by the IR.
struct DropContext<'a> {
    types: Types<'a>,
    ids: &'a [FuncId],
    capabilities: &'a crate::aggregate::Capabilities,
}
fn enum_slot(
    b: &mut FunctionBuilder<'_>,
    representation: &Layout,
    fields: &[Option<cl::Value>],
) -> cl::StackSlot {
    let slot = b.create_sized_stack_slot(cl::StackSlotData::new(
        cl::StackSlotKind::ExplicitSlot,
        representation.size.max(1),
        representation.align_shift,
    ));
    for (value, offset) in fields.iter().zip(&representation.offsets) {
        if let Some(value) = value {
            b.ins().stack_store(types::I64, *value, slot, *offset);
        }
    }
    slot
}
fn enum_child(
    b: &mut FunctionBuilder<'_>,
    slot: cl::StackSlot,
    offset: i32,
    ty: Type,
    types: Types<'_>,
) -> Vec<Option<cl::Value>> {
    let child = layout(ty, types).expect("validated payload layout");
    components(ty, types)
        .into_iter()
        .zip(child.offsets)
        .map(|(ty, relative)| {
            machine_type(ty).map(|ty| {
                b.ins()
                    .stack_load(cl::types::I64, ty, slot, offset + relative)
            })
        })
        .collect()
}
fn destroy_value(
    b: &mut FunctionBuilder<'_>,
    module: &mut ObjectModule,
    context: &DropContext<'_>,
    ty: Type,
    fields: &[Option<cl::Value>],
) {
    if !context.capabilities.get(ty).needs_drop {
        return;
    }
    let types = context.types;
    if let Type::Enum(n) = ty {
        let (representation, offsets) =
            crate::native_layout::enum_layout(n, types).expect("validated enum layout");
        let slot = enum_slot(b, &representation, fields);
        let tag = fields[0].expect("enum tag");
        let continuation = b.create_block();
        for (variant, declaration) in types.structs[n]
            .variants
            .as_ref()
            .unwrap()
            .iter()
            .enumerate()
        {
            if !declaration
                .fields
                .iter()
                .any(|(_, ty)| context.capabilities.get(*ty).needs_drop)
            {
                continue;
            }
            let selected = b.create_block();
            let next = b.create_block();
            let condition = b.ins().icmp_imm_u(IntCC::Equal, tag, variant as i64);
            b.ins().brif(condition, selected, &[], next, &[]);
            b.switch_to_block(selected);
            for (index, (_, child)) in declaration.fields.iter().enumerate().rev() {
                if context.capabilities.get(*child).needs_drop {
                    let values = enum_child(b, slot, offsets[variant][index], *child, types);
                    destroy_value(b, module, context, *child, &values);
                }
            }
            b.ins().jump(continuation, &[]);
            b.switch_to_block(next);
        }
        b.ins().jump(continuation, &[]);
        b.switch_to_block(continuation);
        return;
    }
    if let Type::Struct(n) = ty
        && let Some(destructor) = types.structs[n].destructor
    {
        let args = fields.iter().flatten().copied().collect::<Vec<_>>();
        let callee = module.declare_func_in_func(context.ids[destructor], b.func);
        b.ins().call(callee, &args);
    }
    let mut end = fields.len();
    for child in types.children(ty).into_iter().rev() {
        let start = end - components(child, types).len();
        destroy_value(b, module, context, child, &fields[start..end]);
        end = start;
    }
}
fn destroy_place(
    b: &mut FunctionBuilder<'_>,
    module: &mut ObjectModule,
    context: &DropContext<'_>,
    ty: Type,
    fields: impl FnOnce(&mut FunctionBuilder<'_>) -> Vec<Option<cl::Value>>,
    flag: Option<cranelift_frontend::Variable>,
) {
    let continuation = flag.map(|flag| {
        let occupied = b.use_var(flag);
        let destroy = b.create_block();
        let next = b.create_block();
        b.ins().brif(occupied, destroy, &[], next, &[]);
        b.switch_to_block(destroy);
        next
    });
    let fields = fields(b);
    destroy_value(b, module, context, ty, &fields);
    if let Some(next) = continuation {
        b.ins().jump(next, &[]);
        b.switch_to_block(next);
    }
}

struct Symbols<'a> {
    functions: &'a [FuncId],
    data: &'a [cranelift_module::DataId],
    storage: &'a [crate::static_data::StaticData],
}
fn lower_function(
    module: &mut ObjectModule,
    runtime: &Runtime,
    symbols: &Symbols<'_>,
    id: FuncId,
    f: &ir::Function,
    source: &Source,
    structs: Types<'_>,
) -> Result<(), String> {
    let ids = symbols.functions;
    let statics = (symbols.data, symbols.storage);
    let capabilities =
        crate::aggregate::Capabilities::derive(structs).expect("validated capabilities");
    let mut ctx = module.make_context();
    ctx.func.signature = signature(module, &f.parameters, f.result, structs);
    ctx.func.name = UserFuncName::user(0, id.as_u32());
    let mut frontend = FunctionBuilderContext::new();
    let mut b = FunctionBuilder::new(&mut ctx.func, &mut frontend);
    let blocks: Vec<_> = f.blocks.iter().map(|_| b.create_block()).collect();
    b.append_block_params_for_function_params(blocks[f.entry.0]);
    let mut machine_index = usize::from(structs.is_compound(f.result));
    let parameters: Vec<_> = f
        .parameters
        .iter()
        .map(|t| {
            let start = machine_index;
            machine_index += components(*t, structs)
                .into_iter()
                .filter_map(machine_type)
                .count();
            start
        })
        .collect();
    let variables: Vec<_> = f
        .places
        .iter()
        .map(|p| machine_type(p.ty).map(|t| b.declare_var(t)))
        .collect();
    let aggregate_variables: Vec<Vec<_>> = f
        .places
        .iter()
        .map(|p| {
            if structs.is_compound(p.ty) {
                components(p.ty, structs)
                    .into_iter()
                    .map(|t| machine_type(t).map(|t| b.declare_var(t)))
                    .collect()
            } else {
                vec![]
            }
        })
        .collect();
    let layouts = f
        .places
        .iter()
        .map(|p| layout(p.ty, structs))
        .collect::<Result<Vec<_>, _>>()?;
    let struct_layouts = structs
        .all()
        .map(|ty| layout(ty, structs))
        .collect::<Result<Vec<_>, _>>()?;
    let drop_context = DropContext {
        types: structs,
        ids,
        capabilities: &capabilities,
    };
    let mut slots = vec![None; f.places.len()];
    for original in f.blocks.iter().flat_map(|b| &b.instructions) {
        if let Some(source) = advanced::source(&original.kind)
            && let crate::enums::ObservationSource::Place { place, .. } = *source
            && slots[place.0].is_none()
        {
            let layout = &layouts[place.0];
            slots[place.0] = Some(b.create_sized_stack_slot(cl::StackSlotData::new(
                cl::StackSlotKind::ExplicitSlot,
                layout.size.max(1),
                layout.align_shift,
            )));
        }
        let normalized = crate::enums::read_instruction(original);
        let instruction = &*normalized;
        if let ir::InstructionKind::Borrow { place, .. } = instruction.kind
            && slots[place.0].is_none()
        {
            let layout = &layouts[place.0];
            slots[place.0] = Some(b.create_sized_stack_slot(cl::StackSlotData::new(
                cl::StackSlotKind::ExplicitSlot,
                layout.size.max(1),
                layout.align_shift,
            )));
        }
    }
    for plan in &f.accesses {
        let p = plan.root.0;
        if f.places[p].ty.referent().is_none() && slots[p].is_none() {
            let layout = &layouts[p];
            slots[p] = Some(b.create_sized_stack_slot(cl::StackSlotData::new(
                cl::StackSlotKind::ExplicitSlot,
                layout.size.max(1),
                layout.align_shift,
            )));
        }
    }
    let access_offsets: Vec<_> = f
        .accesses
        .iter()
        .map(|_| b.declare_var(types::I64))
        .collect();
    let access_pointers: Vec<_> = f
        .accesses
        .iter()
        .map(|_| b.declare_var(types::I64))
        .collect();
    let access_layouts = f
        .accesses
        .iter()
        .map(|p| indexed_layout(p, f, structs, &struct_layouts))
        .collect::<Result<Vec<_>, _>>()?;
    let mut flags = vec![None; f.places.len()];
    let selections: HashMap<_, _> = f
        .blocks
        .iter()
        .flat_map(|b| &b.instructions)
        .filter_map(|i| {
            if let Some(ir::Value {
                id,
                ty: Type::EnumSelection(n, _),
            }) = i.result
            {
                Some((id, (n, b.declare_var(types::I64))))
            } else {
                None
            }
        })
        .collect();
    let captures: HashMap<_, _> = f
        .blocks
        .iter()
        .enumerate()
        .filter_map(|(id, block)| {
            block.instructions.iter().find_map(|i| {
                if let ir::InstructionKind::MatchCapture(c) = &i.kind {
                    Some((ir::BlockId(id), (c.ty, b.declare_var(types::I64))))
                } else {
                    None
                }
            })
        })
        .collect();
    for original in f.blocks.iter().flat_map(|b| &b.instructions) {
        let normalized = crate::enums::read_instruction(original);
        let instruction = &*normalized;
        let place = match instruction.kind {
            ir::InstructionKind::CleanupIf(p)
            | ir::InstructionKind::Replace {
                place: p,
                conditional: true,
                ..
            } => Some(p),
            _ => None,
        };
        if let Some(p) = place
            && flags[p.0].is_none()
        {
            flags[p.0] = Some(b.declare_var(types::I8));
        }
    }
    // Entry must be first in machine layout, even for a raw IR with another ID.
    let order = std::iter::once(f.entry.0).chain((0..f.blocks.len()).filter(|i| *i != f.entry.0));
    for index in order {
        b.switch_to_block(blocks[index]);
        if index == f.entry.0 {
            for flag in flags.iter().flatten() {
                let absent = b.ins().iconst(types::I8, 0);
                b.def_var(*flag, absent);
            }
        }
        let mut values: HashMap<ir::ValueId, (Type, Option<cl::Value>)> = HashMap::new();
        let mut aggregates: HashMap<ir::ValueId, Vec<Option<cl::Value>>> = HashMap::new();
        for original in &f.blocks[index].instructions {
            if let ir::InstructionKind::MatchCapture(c) = &original.kind {
                use crate::enums::ObservationSource as S;
                let ptr = match c.source {
                    S::Value(v) => {
                        let fields = aggregates
                            .get(&v)
                            .cloned()
                            .unwrap_or_else(|| vec![values[&v].1]);
                        let representation = layout(c.ty, structs)?;
                        let slot = enum_slot(&mut b, &representation, &fields);
                        b.ins().stack_addr(types::I64, slot, 0)
                    }
                    S::Place { place, field } => {
                        let offset =
                            projection(f.places[place.0].ty, field, structs, &struct_layouts).0;
                        b.ins()
                            .stack_addr(types::I64, slots[place.0].unwrap(), offset)
                    }
                    S::Reference { reference, field } => {
                        let ptr = b.use_var(variables[reference.0].unwrap());
                        let offset = projection(
                            f.places[reference.0].ty.referent().unwrap(),
                            field,
                            structs,
                            &struct_layouts,
                        )
                        .0;
                        b.ins().iadd_imm_s(ptr, i64::from(offset))
                    }
                    S::Indexed(id) => indexed_pointer(
                        &mut b,
                        &f.accesses[id.0],
                        f,
                        &variables,
                        &slots,
                        access_offsets[id.0],
                    ),
                };
                b.def_var(captures[&ir::BlockId(index)].1, ptr);
                continue;
            }
            if let ir::InstructionKind::MatchProbe { capture, candidate } = &original.kind {
                let (_, plan) = crate::advanced_ir::candidate(f, *capture, *candidate)?;
                let ptr = b.use_var(captures[capture].1);
                let value = advanced::probe(&mut b, &plan.pattern, ptr, structs)?;
                values.insert(original.result.unwrap().id, (Type::Bool, Some(value)));
                continue;
            }
            if let ir::InstructionKind::MatchBind {
                capture, bindings, ..
            } = &original.kind
            {
                let (ty, var) = captures[capture];
                let ptr = b.use_var(var);
                for binding in bindings {
                    let p = binding.place;
                    let offset = advanced::offset(ty, binding.path, structs)?;
                    let ty = f.places[p.0].ty;
                    let values = if binding.access == crate::patterns::Access::Value {
                        components(ty, structs)
                            .into_iter()
                            .zip(&layouts[p.0].offsets)
                            .map(|(t, relative)| {
                                machine_type(t).map(|t| {
                                    b.ins()
                                        .load(t, cl::MemFlagsData::new(), ptr, offset + relative)
                                })
                            })
                            .collect::<Vec<_>>()
                    } else {
                        vec![Some(b.ins().iadd_imm_s(ptr, i64::from(offset)))]
                    };
                    for (j, value) in values.into_iter().enumerate() {
                        if let Some(value) = value {
                            if let Some(slot) = slots[p.0] {
                                b.ins().stack_store(
                                    types::I64,
                                    value,
                                    slot,
                                    layouts[p.0].offsets[j],
                                );
                            } else {
                                let var = if structs.is_compound(ty) {
                                    aggregate_variables[p.0][j]
                                } else {
                                    variables[p.0]
                                };
                                b.def_var(var.unwrap(), value);
                            }
                        }
                    }
                    if let Some(flag) = flags[p.0] {
                        let live = b.ins().iconst(types::I8, 1);
                        b.def_var(flag, live);
                    }
                }
                continue;
            }
            if matches!(
                original.kind,
                ir::InstructionKind::MatchGuard { .. } | ir::InstructionKind::MatchFail(_)
            ) {
                continue;
            }
            if let ir::InstructionKind::EnumSelect { source, .. } = &original.kind {
                use crate::enums::ObservationSource as S;
                let result = original.result.unwrap();
                let (n, var) = selections[&result.id];
                let ptr = match **source {
                    S::Value(v) => {
                        let fields = aggregates
                            .get(&v)
                            .cloned()
                            .unwrap_or_else(|| vec![values[&v].1]);
                        let representation = layout(Type::Enum(n), structs)?;
                        let slot = enum_slot(&mut b, &representation, &fields);
                        b.ins().stack_addr(types::I64, slot, 0)
                    }
                    S::Place { place, field } => {
                        let offset =
                            projection(f.places[place.0].ty, field, structs, &struct_layouts).0;
                        b.ins()
                            .stack_addr(types::I64, slots[place.0].unwrap(), offset)
                    }
                    S::Reference { reference, field } => {
                        let pointer = b.use_var(variables[reference.0].unwrap());
                        let offset = projection(
                            f.places[reference.0].ty.referent().unwrap(),
                            field,
                            structs,
                            &struct_layouts,
                        )
                        .0;
                        b.ins().iadd_imm_s(pointer, i64::from(offset))
                    }
                    S::Indexed(id) => indexed_pointer(
                        &mut b,
                        &f.accesses[id.0],
                        f,
                        &variables,
                        &slots,
                        access_offsets[id.0],
                    ),
                };
                b.def_var(var, ptr);
                continue;
            }
            if let ir::InstructionKind::EnumBind {
                selection,
                variant,
                bindings,
            } = &original.kind
            {
                let (n, var) = selections[selection];
                let pointer = b.use_var(var);
                if let Some(variant) = variant {
                    let (_, offsets) = crate::native_layout::enum_layout(n, structs)?;
                    for (component, binding) in bindings.iter().enumerate() {
                        if let Some(p) = binding {
                            let ty = f.places[p.0].ty;
                            for (j, t) in components(ty, structs).into_iter().enumerate() {
                                if let Some(t) = machine_type(t) {
                                    let value = b.ins().load(
                                        t,
                                        cl::MemFlagsData::new(),
                                        pointer,
                                        offsets[*variant][component] + layouts[p.0].offsets[j],
                                    );
                                    if let Some(slot) = slots[p.0] {
                                        b.ins().stack_store(
                                            types::I64,
                                            value,
                                            slot,
                                            layouts[p.0].offsets[j],
                                        );
                                    } else {
                                        let var = if structs.is_compound(ty) {
                                            aggregate_variables[p.0][j]
                                        } else {
                                            variables[p.0]
                                        };
                                        b.def_var(var.unwrap(), value);
                                    }
                                }
                            }
                            if let Some(flag) = flags[p.0] {
                                let live = b.ins().iconst(types::I8, 1);
                                b.def_var(flag, live);
                            }
                        }
                    }
                }
                continue;
            }
            let normalized = crate::enums::read_instruction(original);
            let instruction = &*normalized;
            if let ir::InstructionKind::Receiver(p) = instruction.kind {
                let mut parameter = parameters[0];
                for (component, var) in aggregate_variables[p.0].iter().enumerate() {
                    if let Some(var) = var {
                        let value = b.block_params(blocks[f.entry.0])[parameter];
                        parameter += 1;
                        if let Some(slot) = slots[p.0] {
                            b.ins().stack_store(
                                types::I64,
                                value,
                                slot,
                                layouts[p.0].offsets[component],
                            );
                        } else {
                            b.def_var(*var, value);
                        }
                    }
                }
                continue;
            }
            let destruction = match instruction.kind {
                ir::InstructionKind::Destroy(p) | ir::InstructionKind::Cleanup(p) => {
                    Some((p, false))
                }
                ir::InstructionKind::CleanupIf(p) => Some((p, true)),
                ir::InstructionKind::Replace {
                    place, conditional, ..
                } => Some((place, conditional)),
                _ => None,
            };
            if let Some((p, conditional)) = destruction
                && capabilities.get(f.places[p.0].ty).needs_drop
            {
                destroy_place(
                    &mut b,
                    module,
                    &drop_context,
                    f.places[p.0].ty,
                    |b| {
                        read_fields(
                            b,
                            slots[p.0],
                            &layouts[p.0],
                            &aggregate_variables[p.0],
                            &components(f.places[p.0].ty, structs),
                        )
                    },
                    if conditional { flags[p.0] } else { None },
                );
            }
            let flag_update = match instruction.kind {
                ir::InstructionKind::Store { place, .. }
                | ir::InstructionKind::Initialize { place, .. }
                | ir::InstructionKind::Replace { place, .. } => Some((place, true)),
                ir::InstructionKind::Move(p)
                | ir::InstructionKind::Destroy(p)
                | ir::InstructionKind::Cleanup(p)
                | ir::InstructionKind::CleanupIf(p)
                | ir::InstructionKind::Declare(p) => Some((p, false)),
                _ => None,
            };
            if let Some((p, live)) = flag_update
                && let Some(flag) = flags[p.0]
            {
                let value = b.ins().iconst(types::I8, i64::from(live));
                b.def_var(flag, value);
            }
            if let ir::InstructionKind::EnterScope(scope) = instruction.kind {
                for (p, flag) in f.places.iter().zip(&flags) {
                    if p.scope == scope
                        && let Some(flag) = flag
                    {
                        let absent = b.ins().iconst(types::I8, 0);
                        b.def_var(*flag, absent);
                    }
                }
            }
            if matches!(
                instruction.kind,
                ir::InstructionKind::Destroy(_)
                    | ir::InstructionKind::Cleanup(_)
                    | ir::InstructionKind::CleanupIf(_)
            ) {
                continue;
            }
            let aggregate_type = instruction
                .result
                .map(|v| v.ty)
                .filter(|t| structs.is_compound(*t));
            if let Some(ty) = aggregate_type {
                let fields = match &instruction.kind {
                    ir::InstructionKind::Const(ir::Constant::Enum(variant)) => {
                        pack_enum(&mut b, *variant, &[], structs)?
                    }
                    ir::InstructionKind::EnumConstruct { variant, fields } => {
                        let inputs = fields
                            .iter()
                            .map(|v| {
                                aggregates
                                    .get(v)
                                    .cloned()
                                    .unwrap_or_else(|| vec![values[v].1])
                            })
                            .collect::<Vec<_>>();
                        pack_enum(&mut b, *variant, &inputs, structs)?
                    }
                    ir::InstructionKind::ReadIndexed(id) => {
                        let ptr = indexed_pointer(
                            &mut b,
                            &f.accesses[id.0],
                            f,
                            &variables,
                            &slots,
                            access_offsets[id.0],
                        );
                        let child = layout(ty, structs)?;
                        components(ty, structs)
                            .into_iter()
                            .enumerate()
                            .map(|(i, t)| {
                                machine_type(t).map(|t| {
                                    b.ins()
                                        .load(t, cl::MemFlagsData::new(), ptr, child.offsets[i])
                                })
                            })
                            .collect()
                    }
                    ir::InstructionKind::Parameter(i) => {
                        let mut offset = parameters[*i];
                        components(ty, structs)
                            .into_iter()
                            .map(|t| {
                                machine_type(t).map(|_| {
                                    let value = b.block_params(blocks[f.entry.0])[offset];
                                    offset += 1;
                                    value
                                })
                            })
                            .collect()
                    }
                    ir::InstructionKind::Load(p) | ir::InstructionKind::Move(p) => read_fields(
                        &mut b,
                        slots[p.0],
                        &layouts[p.0],
                        &aggregate_variables[p.0],
                        &components(ty, structs),
                    ),
                    ir::InstructionKind::Field { owner, field } => {
                        let (offset, start) =
                            projection(f.places[owner.0].ty, *field, structs, &struct_layouts);
                        let child = layout(ty, structs)?;
                        components(ty, structs)
                            .into_iter()
                            .enumerate()
                            .map(|(i, t)| {
                                machine_type(t).map(|t| {
                                    if let Some(slot) = slots[owner.0] {
                                        let offset = offset
                                            .checked_add(child.offsets[i])
                                            .expect("validated layout budget");
                                        b.ins().stack_load(types::I64, t, slot, offset)
                                    } else {
                                        b.use_var(aggregate_variables[owner.0][start + i].unwrap())
                                    }
                                })
                            })
                            .collect()
                    }
                    ir::InstructionKind::ReadRef { reference, field } => {
                        let pointer = b.use_var(variables[reference.0].unwrap());
                        let offset = projection(
                            f.places[reference.0].ty.referent().unwrap(),
                            *field,
                            structs,
                            &struct_layouts,
                        )
                        .0;
                        let child = layout(ty, structs)?;
                        components(ty, structs)
                            .into_iter()
                            .enumerate()
                            .map(|(i, t)| {
                                machine_type(t).map(|t| {
                                    let offset = offset
                                        .checked_add(child.offsets[i])
                                        .expect("validated layout budget");
                                    b.ins().load(t, cl::MemFlagsData::new(), pointer, offset)
                                })
                            })
                            .collect()
                    }
                    ir::InstructionKind::Construct { fields, .. }
                    | ir::InstructionKind::Array {
                        elements: fields, ..
                    } => fields
                        .iter()
                        .flat_map(|v| {
                            aggregates
                                .get(v)
                                .cloned()
                                .unwrap_or_else(|| vec![values[v].1])
                        })
                        .collect(),
                    ir::InstructionKind::Call {
                        function,
                        arguments,
                    } => {
                        // Internal aggregate returns use caller-owned scratch storage,
                        // avoiding unsupported arbitrary platform multi-value returns.
                        let count = components(ty, structs).len();
                        let size = u32::try_from(
                            count.checked_mul(8).ok_or("aggregate return too large")?,
                        )
                        .map_err(|_| "aggregate return too large")?;
                        let slot = b.create_sized_stack_slot(cl::StackSlotData::new(
                            cl::StackSlotKind::ExplicitSlot,
                            size.max(8),
                            3,
                        ));
                        let pointer =
                            b.ins()
                                .stack_addr(module.target_config().pointer_type(), slot, 0);
                        let mut args = vec![pointer];
                        for arg in arguments {
                            if let Some(fields) = aggregates.get(arg) {
                                args.extend(fields.iter().flatten().copied());
                            } else {
                                args.extend(values[arg].1);
                            }
                        }
                        let callee = module.declare_func_in_func(ids[function.0], b.func);
                        b.ins().call(callee, &args);
                        components(ty, structs)
                            .into_iter()
                            .enumerate()
                            .map(|(i, t)| {
                                machine_type(t).map(|t| {
                                    b.ins().stack_load(
                                        module.target_config().pointer_type(),
                                        t,
                                        slot,
                                        (i * 8) as i32,
                                    )
                                })
                            })
                            .collect()
                    }
                    _ => {
                        return Err(
                            "backend implementation error: invalid aggregate operation".into()
                        );
                    }
                };
                aggregates.insert(instruction.result.unwrap().id, fields);
                continue;
            }
            if let ir::InstructionKind::Store { place, value }
            | ir::InstructionKind::Initialize { place, value }
            | ir::InstructionKind::Replace { place, value, .. } = instruction.kind
                && let Some(fields) = aggregates.get(&value)
            {
                for (index, field) in fields.iter().enumerate() {
                    if let Some(field) = field {
                        if let Some(slot) = slots[place.0] {
                            b.ins().stack_store(
                                types::I64,
                                *field,
                                slot,
                                layouts[place.0].offsets[index],
                            );
                        } else {
                            b.def_var(aggregate_variables[place.0][index].unwrap(), *field);
                        }
                    }
                }
                continue;
            }
            b.set_srcloc(cl::SourceLoc::new(
                u32::try_from(instruction.span.start).unwrap_or(u32::MAX),
            ));
            let get = |id: ir::ValueId| {
                values
                    .get(&id)
                    .copied()
                    .ok_or_else(|| "backend implementation error: missing IR value".to_string())
            };
            let payload = |id: ir::ValueId| {
                get(id)?
                    .1
                    .ok_or_else(|| "backend implementation error: unit operand".to_string())
            };
            let ty = instruction.result.map(|v| v.ty);
            let result = match &instruction.kind {
                ir::InstructionKind::MatchCapture(_)
                | ir::InstructionKind::MatchProbe { .. }
                | ir::InstructionKind::MatchGuard { .. }
                | ir::InstructionKind::MatchBind { .. }
                | ir::InstructionKind::MatchFail(_) => {
                    return Err(
                        "advanced match instruction escaped validated native dispatch".into(),
                    );
                }
                ir::InstructionKind::EnumSelect { .. } | ir::InstructionKind::EnumBind { .. } => {
                    unreachable!("handled match protocol")
                }
                ir::InstructionKind::EnumConstruct { variant, .. } => {
                    Some(b.ins().iconst(types::I32, variant.index as i64))
                }
                ir::InstructionKind::BeginIndexed(id) => {
                    let offset = b
                        .ins()
                        .iconst(types::I64, i64::from(access_layouts[id.0].0));
                    b.def_var(access_offsets[id.0], offset);
                    None
                }
                ir::InstructionKind::CheckIndex {
                    access,
                    step,
                    value,
                } => {
                    let (length, stride) = access_layouts[access.0].1[*step];
                    let (index_type, index) = get(*value)?;
                    let index = index.ok_or("missing index payload")?;
                    // Unsigned comparison also rejects every negative signed value.
                    // Extend the original width first; never narrow before checking.
                    let wide = if index_type.integer().is_some_and(|i| i.bits() < 64) {
                        if signed(index_type) {
                            b.ins().sextend(types::I64, index)
                        } else {
                            b.ins().uextend(types::I64, index)
                        }
                    } else {
                        index
                    };
                    let invalid =
                        b.ins()
                            .icmp_imm_s(IntCC::UnsignedGreaterThanOrEqual, wide, length as i64);
                    panic_if(
                        &mut b,
                        module,
                        runtime,
                        invalid,
                        source,
                        instruction.span,
                        "array index out of bounds",
                    )?;
                    let relative = b.ins().imul_imm_s(wide, i64::from(stride));
                    let previous = b.use_var(access_offsets[access.0]);
                    let offset = b.ins().iadd(previous, relative);
                    b.def_var(access_offsets[access.0], offset);
                    None
                }
                ir::InstructionKind::ProtectIndexed(id) => {
                    let ptr = indexed_pointer(
                        &mut b,
                        &f.accesses[id.0],
                        f,
                        &variables,
                        &slots,
                        access_offsets[id.0],
                    );
                    b.def_var(access_pointers[id.0], ptr);
                    None
                }
                ir::InstructionKind::ReadIndexed(id) => {
                    let ptr = indexed_pointer(
                        &mut b,
                        &f.accesses[id.0],
                        f,
                        &variables,
                        &slots,
                        access_offsets[id.0],
                    );
                    machine_type(ty.unwrap())
                        .map(|t| b.ins().load(t, cl::MemFlagsData::new(), ptr, 0))
                }
                ir::InstructionKind::WriteIndexed { access, value } => {
                    let ptr = b.use_var(access_pointers[access.0]);
                    if let Some(value) = get(*value)?.1 {
                        b.ins().store(cl::MemFlagsData::new(), value, ptr, 0);
                    }
                    None
                }
                ir::InstructionKind::Length(p) => {
                    let ty = f.places[p.0].ty;
                    let Type::Array(a) = ty.referent().unwrap_or(ty) else {
                        unreachable!("validated length query");
                    };
                    Some(b.ins().iconst(types::I64, structs.arrays[a].length as i64))
                }

                ir::InstructionKind::StaticRef { storage, field } => {
                    let global = module.declare_data_in_func(statics.0[storage.0], b.func);
                    let ptr = b
                        .ins()
                        .symbol_value(module.target_config().pointer_type(), global);
                    let offset =
                        projection(statics.1[storage.0].ty, *field, structs, &struct_layouts).0;
                    Some(b.ins().iadd_imm_s(ptr, i64::from(offset)))
                }
                ir::InstructionKind::Borrow { place, field, .. } => {
                    let offset =
                        projection(f.places[place.0].ty, *field, structs, &struct_layouts).0;
                    Some(
                        b.ins()
                            .stack_addr(types::I64, slots[place.0].unwrap(), offset),
                    )
                }
                ir::InstructionKind::Reborrow { parent, field, .. } => {
                    let pointer = b.use_var(variables[parent.0].unwrap());
                    let offset = projection(
                        f.places[parent.0].ty.referent().unwrap(),
                        *field,
                        structs,
                        &struct_layouts,
                    )
                    .0;
                    Some(b.ins().iadd_imm_s(pointer, i64::from(offset)))
                }
                ir::InstructionKind::ReadRef { reference, field } => {
                    let pointer = b.use_var(variables[reference.0].unwrap());
                    let offset = projection(
                        f.places[reference.0].ty.referent().unwrap(),
                        *field,
                        structs,
                        &struct_layouts,
                    )
                    .0;
                    machine_type(ty.unwrap())
                        .map(|ty| b.ins().load(ty, cl::MemFlagsData::new(), pointer, offset))
                }
                ir::InstructionKind::WriteRef {
                    reference,
                    field,
                    value,
                } => {
                    let pointer = b.use_var(variables[reference.0].unwrap());
                    let offset = projection(
                        f.places[reference.0].ty.referent().unwrap(),
                        *field,
                        structs,
                        &struct_layouts,
                    )
                    .0;
                    if let Some(value) = get(*value)?.1 {
                        b.ins()
                            .store(cl::MemFlagsData::new(), value, pointer, offset);
                    }
                    None
                }
                ir::InstructionKind::ProtectRef(_)
                | ir::InstructionKind::ProtectField { .. }
                | ir::InstructionKind::ProtectRefField { .. } => None,
                ir::InstructionKind::WriteField {
                    owner,
                    field,
                    value,
                } => {
                    if let Some(value) = get(*value)?.1 {
                        if let Some(slot) = slots[owner.0] {
                            b.ins().stack_store(
                                types::I64,
                                value,
                                slot,
                                projection(f.places[owner.0].ty, *field, structs, &struct_layouts)
                                    .0,
                            );
                        } else {
                            b.def_var(
                                aggregate_variables[owner.0][projection(
                                    f.places[owner.0].ty,
                                    *field,
                                    structs,
                                    &struct_layouts,
                                )
                                .1]
                                    .unwrap(),
                                value,
                            );
                        }
                    }
                    None
                }
                ir::InstructionKind::Receiver(_)
                | ir::InstructionKind::Destroy(_)
                | ir::InstructionKind::Cleanup(_)
                | ir::InstructionKind::CleanupIf(_) => unreachable!("handled above"),
                #[cfg(test)]
                ir::InstructionKind::Trace(v) => {
                    // Eight hexadecimal ASCII bytes per executed test helper call.
                    // This variant and lowering do not exist in production builds.
                    let slot = b.create_sized_stack_slot(cl::StackSlotData::new(
                        cl::StackSlotKind::ExplicitSlot,
                        8,
                        2,
                    ));
                    let ptr_ty = module.target_config().pointer_type();
                    let event = payload(*v)?;
                    for digit in 0..8 {
                        let shifted = b.ins().ushr_imm_u(event, (7 - digit) * 4);
                        let nibble = b.ins().band_imm_u(shifted, 15);
                        let letter = b.ins().icmp_imm_u(IntCC::UnsignedGreaterThan, nibble, 9);
                        let number = b.ins().iadd_imm_u(nibble, 48);
                        let alpha = b.ins().iadd_imm_u(nibble, 87);
                        let ascii = b.ins().select(letter, alpha, number);
                        let byte = b.ins().ireduce(types::I8, ascii);
                        b.ins().stack_store(ptr_ty, byte, slot, digit as i32);
                    }
                    let pointer = b.ins().stack_addr(ptr_ty, slot, 0);
                    let fd = b.ins().iconst(types::I32, 1);
                    let len = b
                        .ins()
                        .iconst(if cfg!(windows) { types::I32 } else { ptr_ty }, 8);
                    let write = module.declare_func_in_func(runtime.write, b.func);
                    b.ins().call(write, &[fd, pointer, len]);
                    None
                }
                // Validation resets initialization facts; the next stores define
                // fresh SSA values without allocating new runtime identities.
                ir::InstructionKind::EndExpression
                | ir::InstructionKind::EnterScope(_)
                | ir::InstructionKind::ExitScope(_)
                | ir::InstructionKind::Declare(_)
                | ir::InstructionKind::Protect(_) => None,
                ir::InstructionKind::Parameter(i) => machine_type(f.parameters[*i])
                    .map(|_| b.block_params(blocks[f.entry.0])[parameters[*i]]),
                ir::InstructionKind::Const(constant) => match constant {
                    ir::Constant::Enum(v) => Some(b.ins().iconst(types::I32, v.index as i64)),
                    ir::Constant::Unit => None,
                    ir::Constant::Boolean(v) => Some(b.ins().iconst(types::I8, i64::from(*v))),
                    ir::Constant::Integer(n) => {
                        // The validator checked representability. Preserve low bits,
                        // including u64 values above i64::MAX.
                        Some(b.ins().iconst(
                            machine_type(ty.expect("constant type")).expect("integer payload"),
                            *n as u64 as i64,
                        ))
                    }
                },
                ir::InstructionKind::Load(p) | ir::InstructionKind::Move(p) => {
                    machine_type(f.places[p.0].ty).map(|ty| {
                        if let Some(slot) = slots[p.0] {
                            b.ins().stack_load(types::I64, ty, slot, 0)
                        } else {
                            b.use_var(variables[p.0].unwrap())
                        }
                    })
                }
                ir::InstructionKind::Construct { .. } | ir::InstructionKind::Array { .. } => {
                    unreachable!("aggregate handled above")
                }
                ir::InstructionKind::Field { owner, field } => aggregate_variables[owner.0]
                    [projection(f.places[owner.0].ty, *field, structs, &struct_layouts).1]
                    .map(|v| {
                        if let Some(slot) = slots[owner.0] {
                            b.ins().stack_load(
                                types::I64,
                                machine_type(ty.unwrap()).unwrap(),
                                slot,
                                projection(f.places[owner.0].ty, *field, structs, &struct_layouts)
                                    .0,
                            )
                        } else {
                            b.use_var(v)
                        }
                    }),
                ir::InstructionKind::Store { place, value }
                | ir::InstructionKind::Initialize { place, value }
                | ir::InstructionKind::Replace { place, value, .. } => {
                    if let Some(var) = variables[place.0] {
                        if let Some(slot) = slots[place.0] {
                            b.ins().stack_store(types::I64, payload(*value)?, slot, 0);
                        } else {
                            b.def_var(var, payload(*value)?);
                        }
                    }
                    None
                }
                ir::InstructionKind::EnumObserve(source) => {
                    let crate::enums::ObservationSource::Value(value) = **source else {
                        unreachable!("normalized read")
                    };
                    Some(payload(value)?)
                }
                ir::InstructionKind::Widen(value) => {
                    let (from, v) = get(*value)?;
                    let v = v.ok_or("backend implementation error: unit widening")?;
                    let to = machine_type(instruction.result.expect("validated result").ty)
                        .expect("integer");
                    Some(if signed(from) {
                        b.ins().sextend(to, v)
                    } else {
                        b.ins().uextend(to, v)
                    })
                }
                ir::InstructionKind::Convert {
                    value,
                    destination,
                    policy,
                } => Some(convert(
                    &mut b,
                    module,
                    runtime,
                    (get(*value)?.0, *destination, *policy, payload(*value)?),
                    source,
                    instruction.span,
                )?),
                ir::InstructionKind::Unary { op, value } => {
                    let v = payload(*value)?;
                    Some(match op {
                        ir::UnaryOp::Complement => b.ins().bnot(v),
                        ir::UnaryOp::Not => b.ins().bxor_imm_u(v, 1),
                        ir::UnaryOp::Neg => {
                            let min =
                                get(*value)?.0.integer().expect("signed integer").min() as i64;
                            let overflow = b.ins().icmp_imm_s(IntCC::Equal, v, min);
                            panic_if(
                                &mut b,
                                module,
                                runtime,
                                overflow,
                                source,
                                instruction.span,
                                "negation overflow",
                            )?;
                            b.ins().ineg(v)
                        }
                    })
                }
                ir::InstructionKind::Binary {
                    op: op @ (ir::BinaryOp::ShiftLeft | ir::BinaryOp::ShiftRight),
                    left,
                    right,
                } => Some(shift(
                    &mut b,
                    module,
                    runtime,
                    (
                        *op,
                        get(*left)?.0,
                        get(*right)?.0,
                        payload(*left)?,
                        payload(*right)?,
                    ),
                    source,
                    instruction.span,
                )?),
                ir::InstructionKind::Binary { op, left, right } => {
                    let a = payload(*left)?;
                    let c = payload(*right)?;
                    let operand_type = get(*left)?.0;
                    Some(binary(
                        &mut b,
                        module,
                        runtime,
                        (*op, operand_type, a, c),
                        source,
                        instruction.span,
                    )?)
                }
                ir::InstructionKind::Call {
                    function,
                    arguments,
                } => {
                    let mut args = Vec::new();
                    for arg in arguments {
                        if let Some(fields) = aggregates.get(arg) {
                            args.extend(fields.iter().flatten().copied());
                        } else if let Some(v) = get(*arg)?.1 {
                            args.push(v);
                        }
                    }
                    let callee = module.declare_func_in_func(ids[function.0], b.func);
                    let call = b.ins().call(callee, &args);
                    b.inst_results(call).first().copied()
                }
            };
            if let Some(value) = instruction.result {
                values.insert(value.id, (value.ty, result));
            }
        }
        let term = f.blocks[index]
            .terminator
            .as_ref()
            .ok_or("backend implementation error: missing terminator")?;
        match term.kind {
            ir::TerminatorKind::EnumSwitch {
                selection,
                ref targets,
            } => {
                let pointer = b.use_var(selections[&selection].1);
                let tag = b
                    .ins()
                    .load(types::I32, cl::MemFlagsData::new(), pointer, 0);
                let mut switch = cranelift_frontend::Switch::new();
                for (variant, target) in targets.iter().enumerate() {
                    switch.set_entry(variant as u128, blocks[target.0]);
                }
                switch.emit(&mut b, tag, blocks[targets[0].0]);
            }
            ir::TerminatorKind::Return(value) => {
                if let Some(fields) = value.and_then(|v| aggregates.get(&v)) {
                    let pointer = b.block_params(blocks[f.entry.0])[0];
                    for (i, field) in fields.iter().enumerate() {
                        if let Some(field) = field {
                            b.ins()
                                .store(cl::MemFlagsData::new(), *field, pointer, (i * 8) as i32);
                        }
                    }
                    b.ins().return_(&[]);
                } else {
                    let args: Vec<_> = value.and_then(|v| values[&v].1).into_iter().collect();
                    b.ins().return_(&args);
                }
            }
            ir::TerminatorKind::Jump(target) => {
                b.ins().jump(blocks[target.0], &[]);
            }
            ir::TerminatorKind::Branch {
                condition,
                then_block,
                else_block,
            } => {
                let value = values[&condition]
                    .1
                    .ok_or("backend implementation error: unit branch")?;
                b.ins()
                    .brif(value, blocks[then_block.0], &[], blocks[else_block.0], &[]);
            }
        }
    }
    b.seal_all_blocks();
    b.finalize(module.target_config());
    cranelift_codegen::verify_function(&ctx.func, module.isa())
        .map_err(|e| format!("backend verification defect in '{}': {e}", f.name))?;
    module
        .define_function(id, &mut ctx)
        .map_err(|e| format!("backend compilation failed in '{}': {e}", f.name))?;
    Ok(())
}

// Count checks use the full source value before adapting to a machine count.
fn shift(
    b: &mut FunctionBuilder<'_>,
    module: &mut ObjectModule,
    runtime: &Runtime,
    operands: (ir::BinaryOp, Type, Type, cl::Value, cl::Value),
    source: &Source,
    span: Span,
) -> Result<cl::Value, String> {
    let (op, ty, count_ty, value, count) = operands;
    let width = ty.integer().expect("validated shift left operand").bits();
    let count = if count_ty.integer().expect("validated shift count").bits() < 64 {
        if count_ty.signed() {
            b.ins().sextend(types::I64, count)
        } else {
            b.ins().uextend(types::I64, count)
        }
    } else {
        count
    };
    // Unsigned comparison also rejects every sign-extended negative count.
    let invalid = b
        .ins()
        .icmp_imm_s(IntCC::UnsignedGreaterThanOrEqual, count, i64::from(width));
    panic_if(
        b,
        module,
        runtime,
        invalid,
        source,
        span,
        "shift count out of range",
    )?;
    let count = if width < 64 {
        b.ins().ireduce(machine_type(ty).expect("integer"), count)
    } else {
        count
    };
    Ok(if op == ir::BinaryOp::ShiftLeft {
        b.ins().ishl(value, count)
    } else if ty.signed() {
        b.ins().sshr(value, count)
    } else {
        b.ins().ushr(value, count)
    })
}

// Comparisons use the source's mathematical signedness before any reduction.
// A signed source is extended even for unsigned destinations (e.g. i8(-1) to u64).
fn convert(
    b: &mut FunctionBuilder<'_>,
    module: &mut ObjectModule,
    runtime: &Runtime,
    conversion: (Type, Type, crate::integer::ConversionPolicy, cl::Value),
    source: &Source,
    span: Span,
) -> Result<cl::Value, String> {
    use crate::integer::ConversionPolicy;
    let (from, to, policy, value) = conversion;
    let a = from.integer().expect("validated integer source");
    let d = to.integer().expect("validated integer destination");
    let mut value = if a.bits() < 64 {
        if a.signed() {
            b.ins().sextend(types::I64, value)
        } else {
            b.ins().uextend(types::I64, value)
        }
    } else {
        value
    };
    if policy != ConversionPolicy::Wrapping {
        // Both predicates refer to the original value, never a truncated payload.
        let low = if a.min() < d.min() {
            Some(
                b.ins()
                    .icmp_imm_s(IntCC::SignedLessThan, value, d.min() as i64),
            )
        } else {
            None
        };
        let high = if a.max() > d.max() {
            Some(b.ins().icmp_imm_s(
                if a.signed() {
                    IntCC::SignedGreaterThan
                } else {
                    IntCC::UnsignedGreaterThan
                },
                value,
                d.max() as i64,
            ))
        } else {
            None
        };
        for (condition, bound) in [(low, d.min()), (high, d.max())] {
            if let Some(condition) = condition {
                if policy == ConversionPolicy::Checked {
                    panic_if(
                        b,
                        module,
                        runtime,
                        condition,
                        source,
                        span,
                        "checked integer conversion out of range",
                    )?;
                } else {
                    let bound = b.ins().iconst(types::I64, bound as i64);
                    value = b.ins().select(condition, bound, value);
                }
            }
        }
    }
    Ok(if d.bits() < 64 {
        b.ins().ireduce(machine_type(to).expect("integer"), value)
    } else {
        value
    })
}

fn binary(
    b: &mut FunctionBuilder<'_>,
    module: &mut ObjectModule,
    runtime: &Runtime,
    operands: (ir::BinaryOp, Type, cl::Value, cl::Value),
    source: &Source,
    span: Span,
) -> Result<cl::Value, String> {
    use ir::BinaryOp::*;
    let (op, ty, a, c) = operands;
    let is_signed = signed(ty);
    if ty.integer().is_some_and(|i| i.bits() < 32) && matches!(op, Add | Sub | Mul | Div | Rem) {
        let wide = if is_signed { Type::I32 } else { Type::U32 };
        let a = if is_signed {
            b.ins().sextend(types::I32, a)
        } else {
            b.ins().uextend(types::I32, a)
        };
        let c = if is_signed {
            b.ins().sextend(types::I32, c)
        } else {
            b.ins().uextend(types::I32, c)
        };
        let value = binary(b, module, runtime, (op, wide, a, c), source, span)?;
        let range = ty.integer().expect("integer");
        let low = b.ins().icmp_imm_s(
            if is_signed {
                IntCC::SignedLessThan
            } else {
                IntCC::UnsignedLessThan
            },
            value,
            range.min() as i64,
        );
        let high = b.ins().icmp_imm_s(
            if is_signed {
                IntCC::SignedGreaterThan
            } else {
                IntCC::UnsignedGreaterThan
            },
            value,
            range.max() as i64,
        );
        let overflow = b.ins().bor(low, high);
        let message = match op {
            Add => "addition overflow",
            Sub => "subtraction overflow/underflow",
            Mul => "multiplication overflow",
            Div => "signed division overflow",
            _ => "remainder overflow",
        };
        panic_if(b, module, runtime, overflow, source, span, message)?;
        return Ok(b.ins().ireduce(machine_type(ty).expect("integer"), value));
    }
    match op {
        BitAnd => return Ok(b.ins().band(a, c)),
        BitOr => return Ok(b.ins().bor(a, c)),
        BitXor => return Ok(b.ins().bxor(a, c)),
        _ => {}
    }
    if matches!(op, Add | Sub | Mul) {
        let (value, overflow) = match (op, is_signed) {
            (Add, true) => b.ins().sadd_overflow(a, c),
            (Add, false) => b.ins().uadd_overflow(a, c),
            (Sub, true) => b.ins().ssub_overflow(a, c),
            (Sub, false) => b.ins().usub_overflow(a, c),
            (Mul, true) => b.ins().smul_overflow(a, c),
            (Mul, false) => b.ins().umul_overflow(a, c),
            _ => unreachable!(),
        };
        let message = match op {
            Add => "addition overflow",
            Sub => "subtraction overflow/underflow",
            _ => "multiplication overflow",
        };
        panic_if(b, module, runtime, overflow, source, span, message)?;
        return Ok(value);
    }
    if matches!(op, Div | Rem) {
        let zero = b.ins().icmp_imm_s(IntCC::Equal, c, 0);
        panic_if(
            b,
            module,
            runtime,
            zero,
            source,
            span,
            if op == Div {
                "division by zero"
            } else {
                "remainder by zero"
            },
        )?;
        return Ok(if is_signed {
            let minus_one = b.ins().icmp_imm_s(IntCC::Equal, c, -1);
            if op == Div {
                let minimum = b.ins().icmp_imm_s(
                    IntCC::Equal,
                    a,
                    ty.integer().expect("signed integer").min() as i64,
                );
                let overflow = b.ins().band(minimum, minus_one);
                panic_if(
                    b,
                    module,
                    runtime,
                    overflow,
                    source,
                    span,
                    "signed division overflow",
                )?;
                b.ins().sdiv(a, c)
            } else {
                // x % -1 == 0 for every signed x. Substitute +1 before srem
                // so MIN % -1 cannot inherit a hardware division overflow.
                let one = b.ins().iconst(machine_type(ty).expect("integer"), 1);
                let safe_divisor = b.ins().select(minus_one, one, c);
                b.ins().srem(a, safe_divisor)
            }
        } else if op == Div {
            b.ins().udiv(a, c)
        } else {
            b.ins().urem(a, c)
        });
    }
    let cc = match (op, is_signed) {
        (Eq, _) => IntCC::Equal,
        (Ne, _) => IntCC::NotEqual,
        (Lt, true) => IntCC::SignedLessThan,
        (Lt, false) => IntCC::UnsignedLessThan,
        (Le, true) => IntCC::SignedLessThanOrEqual,
        (Le, false) => IntCC::UnsignedLessThanOrEqual,
        (Gt, true) => IntCC::SignedGreaterThan,
        (Gt, false) => IntCC::UnsignedGreaterThan,
        (Ge, true) => IntCC::SignedGreaterThanOrEqual,
        (Ge, false) => IntCC::UnsignedGreaterThanOrEqual,
        _ => return Err("backend implementation error: unsupported binary operation".into()),
    };
    Ok(b.ins().icmp(cc, a, c))
}

// The fixed offset and dynamic strides all use the owner/static layout routine.
fn indexed_layout(
    plan: &crate::indexed::AccessPlan,
    f: &ir::Function,
    types: Types<'_>,
    layouts: &[Layout],
) -> Result<(i32, Vec<(usize, u32)>), String> {
    let root = f.places[plan.root.0].ty;
    let mut ty = root.referent().unwrap_or(root);
    let mut fixed = 0i32;
    let mut dynamic = Vec::new();
    for step in &plan.path {
        match *step {
            crate::indexed::Step::Fixed(step) => {
                fixed = fixed
                    .checked_add(projection(ty, ProjectionPath::step(step), types, layouts).0)
                    .ok_or("indexed offset overflow")?;
                ty = crate::semantic::projected_type(ty, ProjectionPath::step(step), types)
                    .map_err(str::to_string)?;
            }
            crate::indexed::Step::Runtime => {
                let Type::Array(a) = ty else {
                    return Err("invalid indexed type".into());
                };
                let a = types.arrays[a];
                dynamic.push((a.length, layout(a.element, types)?.size));
                ty = a.element;
            }
        }
    }
    Ok((fixed, dynamic))
}
fn indexed_pointer(
    b: &mut FunctionBuilder<'_>,
    plan: &crate::indexed::AccessPlan,
    f: &ir::Function,
    variables: &[Option<cranelift_frontend::Variable>],
    slots: &[Option<cl::StackSlot>],
    offset: cranelift_frontend::Variable,
) -> cl::Value {
    let p = plan.root.0;
    let base = if f.places[p].ty.referent().is_some() {
        b.use_var(variables[p].unwrap())
    } else {
        b.ins().stack_addr(types::I64, slots[p].unwrap(), 0)
    };
    let offset = b.use_var(offset);
    b.ins().iadd(base, offset)
}
