// SPDX-License-Identifier: AGPL-3.0-or-later
#include <locale.h>
#include "Luau/Compiler.h"
#include "Luau/BytecodeBuilder.h"
#include "Luau/BytecodeUtils.h"
#include "Luau/Bytecode.h"
#include "Luau/Common.h"
#include "luacode.h"

#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <stdexcept>
#include <string>

LUAU_FASTFLAG(LuauExperimentalIfLocalSyntax)
LUAU_FASTFLAG(LuauExperimentalWhileLocalSyntax)

static uint32_t readVarInt(const std::string& code, size_t& pos)
{
    uint32_t result = 0;
    for (int shift = 0; shift < 35; shift += 7)
    {
        uint8_t byte = static_cast<uint8_t>(code.at(pos++));
        result |= uint32_t(byte & 127) << shift;
        if (!(byte & 128))
            break;
    }
    return result;
}

static bool scrambleOpcodes(std::string& code)
try
{
    size_t pos = 2;
    for (uint32_t strings = readVarInt(code, pos); strings > 0; strings--)
    {
        uint32_t length = readVarInt(code, pos);
        pos += length;
    }
    while (code.at(pos++) != 0)
        readVarInt(code, pos);

    for (uint32_t functions = readVarInt(code, pos); functions > 0; functions--)
    {
        uint32_t size = readVarInt(code, pos);
        size_t end = pos + size;
        pos += 5;
        uint32_t types = readVarInt(code, pos);
        pos += types;
        uint32_t count = readVarInt(code, pos);
        if (end > code.size() || pos + size_t(count) * 4 > end)
            return false;
        for (uint32_t i = 0; i < count;)
        {
            uint8_t op = static_cast<uint8_t>(code[pos + size_t(i) * 4]);
            if (op >= LOP__COUNT)
                return false;
            code[pos + size_t(i) * 4] = static_cast<char>(op * 227);
            i += Luau::getOpLength(LuauOpcode(op));
        }
        pos = end;
    }
    readVarInt(code, pos);
    return pos == code.size();
}
catch (const std::out_of_range&)
{
    return false;
}

extern "C" char* rakione_luau_compile(const char* source, size_t size, lua_CompileOptions* options, size_t* outsize)
{
    Luau::CompileOptions opts;
    if (options)
    {
        opts.optimizationLevel = options->optimizationLevel;
        opts.debugLevel = options->debugLevel;
        opts.typeInfoLevel = options->typeInfoLevel;
        opts.coverageLevel = options->coverageLevel;
        opts.vectorLib = options->vectorLib;
        opts.vectorCtor = options->vectorCtor;
        opts.vectorType = options->vectorType;
        opts.vectorPrecision = options->vectorPrecision;
        opts.mutableGlobals = options->mutableGlobals;
        opts.userdataTypes = options->userdataTypes;
        opts.librariesWithKnownMembers = options->librariesWithKnownMembers;
        opts.libraryMemberTypeCb = options->libraryMemberTypeCb;
        opts.libraryMemberConstantCb = options->libraryMemberConstantCb;
        opts.disabledBuiltins = options->disabledBuiltins;
    }

    FFlag::LuauExperimentalIfLocalSyntax.value = true;
    FFlag::LuauExperimentalWhileLocalSyntax.value = true;

    static const locale_t c_locale = newlocale(LC_ALL_MASK, "C", (locale_t)0);
    const locale_t previous = c_locale ? uselocale(c_locale) : (locale_t)0;
    std::string bytecode = Luau::compile(std::string(source, size), opts, Luau::ParseOptions());
    if (previous)
        uselocale(previous);
    if (!bytecode.empty() && bytecode[0] != 0 && !scrambleOpcodes(bytecode))
        bytecode = std::string(1, '\0') + "unexpected bytecode layout";


    char* result = static_cast<char*>(malloc(bytecode.size()));
    if (result)
        memcpy(result, bytecode.data(), bytecode.size());
    if (outsize)
        *outsize = result ? bytecode.size() : 0;
    return result;
}
