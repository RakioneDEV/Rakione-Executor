// SPDX-License-Identifier: AGPL-3.0-or-later
#include <cstddef>
#include <mutex>

#define RAKIONE_THUNKS 256

extern "C" {
    __attribute__((visibility("hidden"))) void* rakione_thunk_targets[RAKIONE_THUNKS];
    __attribute__((visibility("hidden"))) void* rakione_raise_fn;
    __attribute__((visibility("hidden"))) extern char rakione_thunk_base[];
}

asm(R"(
.pushsection .text
.p2align 4
.globl rakione_thunk_base
.hidden rakione_thunk_base
rakione_thunk_base:
.set rakione_i, 0
.rept 256
.p2align 4
movl $rakione_i, %eax
jmp rakione_thunk_common
.set rakione_i, rakione_i + 1
.endr

.p2align 4
rakione_thunk_common:
.cfi_startproc
pushq %rbx
.cfi_adjust_cfa_offset 8
.cfi_rel_offset %rbx, 0
movq %rdi, %rbx
leaq rakione_thunk_targets(%rip), %r11
call *(%r11,%rax,8)
cmpl $0x80000000, %eax
je 1f
popq %rbx
.cfi_remember_state
.cfi_adjust_cfa_offset -8
.cfi_restore %rbx
ret
1:
.cfi_restore_state
movq %rbx, %rdi
popq %rbx
.cfi_adjust_cfa_offset -8
.cfi_restore %rbx
jmpq *rakione_raise_fn(%rip)
.cfi_endproc
.popsection
)");

extern "C" void* rakione_thunk_for(void* target) {
    static std::mutex lock;
    std::lock_guard<std::mutex> guard(lock);
    for (std::size_t i = 0; i < RAKIONE_THUNKS; ++i) {
        if (rakione_thunk_targets[i] == nullptr) rakione_thunk_targets[i] = target;
        if (rakione_thunk_targets[i] == target) return rakione_thunk_base + 16 * i;
    }
    return nullptr;
}

extern "C" void rakione_set_raise_fn(void* lua_error_fn) {
    rakione_raise_fn = lua_error_fn;
}

extern "C" {
    __attribute__((visibility("hidden"))) void* rakione_fwd_pcallk;
    __attribute__((visibility("hidden"))) void* rakione_fwd_prepare[2];
    __attribute__((visibility("hidden"))) extern char rakione_fwd_wrapped[];
    __attribute__((visibility("hidden"))) extern char rakione_fwd_hooked[];
}

asm(R"(
.pushsection .text
.macro RAKIONE_FWD name, prepare
.p2align 4
.globl \name
.hidden \name
\name:
.cfi_startproc
pushq %rdi
.cfi_adjust_cfa_offset 8
call *(rakione_fwd_prepare+\prepare)(%rip)
popq %rdi
.cfi_adjust_cfa_offset -8
movl %eax, %esi
movl $-1, %edx
xorl %ecx, %ecx
jmpq *rakione_fwd_pcallk(%rip)
.cfi_endproc
.endm
RAKIONE_FWD rakione_fwd_wrapped, 0
RAKIONE_FWD rakione_fwd_hooked, 8
.popsection
)");

extern "C" void* rakione_fwd_entry(void* pcallk, void* prepare, int hooked) {
    rakione_fwd_prepare[hooked] = prepare;
    rakione_fwd_pcallk = pcallk;
    return hooked ? rakione_fwd_hooked : rakione_fwd_wrapped;
}

extern "C" {
    __attribute__((visibility("hidden"))) void* rakione_nc_classify;
    __attribute__((visibility("hidden"))) void* rakione_nc_handle;
    __attribute__((visibility("hidden"))) void* rakione_nc_orig;
    __attribute__((visibility("hidden"))) void* rakione_nc_prepare;
    __attribute__((visibility("hidden"))) void* rakione_nc_pcallk;
    __attribute__((visibility("hidden"))) extern char rakione_namecall_hook[];
}

asm(R"(
.pushsection .text
.p2align 4
.globl rakione_namecall_hook
.hidden rakione_namecall_hook
rakione_namecall_hook:
.cfi_startproc
pushq %rdi
.cfi_adjust_cfa_offset 8
call *rakione_nc_classify(%rip)
popq %rdi
.cfi_adjust_cfa_offset -8
testl %eax, %eax
jz 1f
pushq %rdi
.cfi_adjust_cfa_offset 8
movl %eax, %esi
call *rakione_nc_prepare(%rip)
popq %rdi
.cfi_adjust_cfa_offset -8
testl %eax, %eax
js 2f
movl %eax, %esi
movl $-1, %edx
xorl %ecx, %ecx
jmpq *rakione_nc_pcallk(%rip)
2:
negl %eax
movl %eax, %esi
jmpq *rakione_nc_handle(%rip)
1:
jmpq *rakione_nc_orig(%rip)
.cfi_endproc
.popsection
)");

extern "C" void* rakione_namecall_hook_setup(void* classify, void* handle, void* orig, void* prepare, void* pcallk) {
    rakione_nc_classify = classify;
    rakione_nc_handle = handle;
    rakione_nc_orig = orig;
    rakione_nc_prepare = prepare;
    rakione_nc_pcallk = pcallk;
    return rakione_namecall_hook;
}

extern "C" {
    __attribute__((visibility("hidden"))) void* rakione_ix_classify;
    __attribute__((visibility("hidden"))) void* rakione_ix_handle;
    __attribute__((visibility("hidden"))) void* rakione_ix_orig;
    __attribute__((visibility("hidden"))) extern char rakione_index_hook[];
}

asm(R"(
.pushsection .text
.p2align 4
.globl rakione_index_hook
.hidden rakione_index_hook
rakione_index_hook:
.cfi_startproc
pushq %rdi
.cfi_adjust_cfa_offset 8
call *rakione_ix_classify(%rip)
popq %rdi
.cfi_adjust_cfa_offset -8
testl %eax, %eax
jz 1f
movl %eax, %esi
jmpq *rakione_ix_handle(%rip)
1:
jmpq *rakione_ix_orig(%rip)
.cfi_endproc
.popsection
)");

extern "C" void* rakione_index_hook_setup(void* classify, void* handle, void* orig) {
    rakione_ix_classify = classify;
    rakione_ix_handle = handle;
    rakione_ix_orig = orig;
    return rakione_index_hook;
}

extern "C" {
    __attribute__((visibility("hidden"))) void* rakione_info_prepare;
    __attribute__((visibility("hidden"))) void* rakione_info_orig;
    __attribute__((visibility("hidden"))) extern char rakione_info_hook[];
}

asm(R"(
.pushsection .text
.p2align 4
.globl rakione_info_hook
.hidden rakione_info_hook
rakione_info_hook:
.cfi_startproc
pushq %rdi
.cfi_adjust_cfa_offset 8
call *rakione_info_prepare(%rip)
popq %rdi
.cfi_adjust_cfa_offset -8
jmpq *rakione_info_orig(%rip)
.cfi_endproc
.popsection
)");

extern "C" void* rakione_info_hook_setup(void* prepare, void* orig) {
    rakione_info_prepare = prepare;
    rakione_info_orig = orig;
    return rakione_info_hook;
}
