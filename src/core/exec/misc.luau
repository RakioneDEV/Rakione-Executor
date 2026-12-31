-- SPDX-License-Identifier: AGPL-3.0-or-later
pcall(function()
    local g = getgenv()
    if g.dofile == nil then
        local load = loadfile
        g.dofile = newcclosure(function(path)
            local chunk, problem = load(path)
            if not chunk then
                error(problem, 2)
            end
            return chunk()
        end)
        g.runfile, g.do_file = g.dofile, g.dofile
    end
    if g.newlclosure == nil then
        g.newlclosure = function(fn)
            if type(fn) ~= "function" then
                error("invalid argument #1 to 'newlclosure' (function expected)", 2)
            end
            return function(...)
                return fn(...)
            end
        end
        g.new_l_closure = g.newlclosure
    end
    if g.iscorescript == nil then
        g.iscorescript = newcclosure(function(script)
            if typeof(script) ~= "Instance" or not script:IsA("LuaSourceContainer") then
                error("invalid argument #1 to 'iscorescript' (script expected)", 2)
            end
            local ok, core = pcall(function()
                if not (script:IsDescendantOf(game:GetService("CorePackages")) or script:IsDescendantOf(game:GetService("CoreGui"))) then
                    return false
                end
                return g.gethiddenproperty(script, "ScriptGuid") ~= ""
            end)
            return ok and core == true
        end)
        g.is_core_script = g.iscorescript
    end
    if g.getproperties == nil then
        local names = __rk_properties
        local function read(object, name)
            return object[name]
        end
        g.getproperties = newcclosure(function(object)
            if typeof(object) ~= "Instance" then
                error("invalid argument #1 to 'getproperties' (Instance expected)", 2)
            end
            local result = {}
            for _, name in names(object) do
                local ok, value = pcall(read, object, name)
                if ok then
                    result[name] = value
                end
            end
            return result
        end)
        g.get_properties = g.getproperties
        g.gethiddenproperties = newcclosure(function(object)
            if typeof(object) ~= "Instance" then
                error("invalid argument #1 to 'gethiddenproperties' (Instance expected)", 2)
            end
            local result = {}
            for _, name in names(object) do
                if not pcall(read, object, name) then
                    local ok, value = pcall(g.gethiddenproperty, object, name)
                    if ok then
                        result[name] = value
                    end
                end
            end
            return result
        end)
        g.get_hidden_properties = g.gethiddenproperties
    end
    if g.createcommchannel == nil then
        g.createcommchannel = g.create_comm_channel
        g.getcommchannel = g.get_comm_channel
    end
    if g.makewriteable == nil then
        local set = setreadonly
        g.makewriteable = newcclosure(function(t)
            set(t, false)
        end)
        g.make_writable, g.make_write_able, g.makewritable = g.makewriteable, g.makewriteable, g.makewriteable
    end
    if g.writecustomasset == nil then
        local write, asset = writefile, getcustomasset
        g.writecustomasset = newcclosure(function(path, data)
            write(path, data)
            return asset(path)
        end)
    end
    if g.gettenv == nil then
        local native = __rk_threadenv
        g.gettenv = function(thread)
            if thread == nil or thread == coroutine.running() then
                return getfenv(0)
            end
            return native(thread)
        end
        g.get_tenv, g.get_thread_env, g.get_thread_environment = g.gettenv, g.gettenv, g.gettenv
        g.getthreadenv, g.getthreadenvironment = g.gettenv, g.gettenv
    end
    if g.getmenv == nil then
        g.getmenv = function(module)
            if typeof(module) ~= "Instance" or not module:IsA("ModuleScript") then
                error("invalid argument #1 to 'getmenv' (ModuleScript expected)", 2)
            end
            for _, fn in getgc() do
                if type(fn) == "function" and islclosure(fn) then
                    local env = getfenv(fn)
                    if rawget(env, "script") == module then
                        return env
                    end
                end
            end
            error("getmenv: the module has no running functions", 2)
        end
        g.get_module_environment, g.getmoduleenvironment = g.getmenv, g.getmenv
    end
    if g.isnetworkowner == nil then
        g.isnetworkowner = newcclosure(function(part)
            if typeof(part) ~= "Instance" or not part:IsA("BasePart") then
                error("invalid argument #1 to 'isnetworkowner' (BasePart expected)", 2)
            end
            return not part.Anchored and part.ReceiveAge == 0
        end)
        g.is_network_owner = g.isnetworkowner
    end
    pcall(function()
        local lib = g.debug
        lib.setinfo = lib.setinfo or __rk_setinfo
        lib.set_info = lib.setinfo
        lib.getregistry = lib.getregistry or getreg
        lib.get_registry = lib.getregistry
        lib.getcallstack = lib.getcallstack
            or function()
                local stack, level = {}, 2
                while true do
                    local fn, line = debug.info(level, "fl")
                    if not fn then
                        return stack
                    end
                    stack[#stack + 1] = { func = fn, currentline = line }
                    level += 1
                end
            end
        lib.get_callstack = lib.getcallstack
        lib.isvalidlevel = lib.isvalidlevel
            or function(level)
                return type(level) == "number" and level >= 1 and debug.info(level + 1, "f") ~= nil
            end
        lib.is_valid_level = lib.isvalidlevel
    end)
    if g.MessageBox == nil then
        local open, poll, close = __rk_box_open, __rk_box_poll, __rk_box_close
        local icons = {
            Error = "dialog-error",
            Question = "dialog-question",
            Warning = "dialog-warning",
            Information = "dialog-information",
        }
        local Box = {}
        Box.__index = Box

        local function finish(box, choice)
            box._id = nil
            if box._callback then
                task.spawn(box._callback, choice)
            end
        end

        function Box:OnChoice(callback)
            self._callback = callback
        end

        function Box:Close()
            if self._id then
                close(self._id)
                finish(self, "ForceClosed")
            end
        end

        function Box:Show()
            if self._id then
                return
            end
            local options = self._options
            local icon = options.Icon
            local id = open(
                tostring(options.Title or ""),
                tostring(options.Text or ""),
                icons[icon] or icon or "",
                tostring(tonumber(options.Duration) or 0),
                table.unpack(options.Buttons or { "Ok" })
            )
            if not id then
                finish(self, "InternalError")
                return
            end
            self._id = id
            local function wait()
                while self._id == id do
                    local choice = poll(id)
                    if choice and self._id == id then
                        finish(self, choice)
                        return
                    end
                    task.wait(0.05)
                end
            end
            if options.Yield == false then
                task.spawn(wait)
            else
                wait()
            end
        end

        g.MessageBox = table.freeze({
            Icons = table.freeze({ Error = "Error", Question = "Question", Warning = "Warning", Information = "Information" }),
            new = newcclosure(function(options)
                options = options or {}
                return setmetatable({ _options = options, _callback = options.Callback }, Box)
            end),
        })
    end
    if g.Regex == nil then
        local match, replace = __rk_regex_match, __rk_regex_replace
        local Pattern = {}
        Pattern.__index = Pattern

        function Pattern:Match(text)
            local captures = match(self._source, text)
            return captures and { Captures = captures }
        end

        function Pattern:Replace(text, with)
            return replace(self._source, text, with)
        end

        g.Regex = table.freeze({
            new = newcclosure(function(source)
                match(source, "")
                return table.freeze(setmetatable({ _source = source }, Pattern))
            end),
            Escape = newcclosure(__rk_regex_escape),
        })
    end
    if g.DirectoryWatcher == nil then
        local open, read, close = __rk_watch_open, __rk_watch_read, __rk_watch_close
        g.DirectoryWatcher = table.freeze({
            new = newcclosure(function(path)
                local id = open(path)
                local folder = string.gsub(path, "[/\\]+$", "")
                local changed = Instance.new("BindableEvent")
                task.spawn(function()
                    while true do
                        local names = read(id)
                        if not names then
                            return
                        end
                        for name in string.gmatch(names, "[^\n]+") do
                            changed:Fire(folder .. "/" .. name)
                        end
                        task.wait(0.1)
                    end
                end)
                return table.freeze({
                    OnChanged = changed.Event,
                    Destroy = function()
                        close(id)
                        changed:Destroy()
                    end,
                })
            end),
        })
    end
    if g.hooksignal == nil then
        local connections = getconnections
        local hooked = {}
        local function find(signal)
            if typeof(signal) ~= "RBXScriptSignal" then
                error("invalid argument #1 (RBXScriptSignal expected)", 3)
            end
            for i, entry in hooked do
                if entry.signal == signal then
                    return i, entry
                end
            end
            return nil
        end
        local function restore(signal)
            local i, entry = find(signal)
            if not i then
                return
            end
            table.remove(hooked, i)
            entry.own:Disconnect()
            for _, connection in entry.replaced do
                pcall(connection.Enable)
            end
        end
        g.hooksignal = newcclosure(function(signal, hook)
            if type(hook) ~= "function" then
                error("invalid argument #2 to 'hooksignal' (function expected)", 2)
            end
            restore(signal)
            local replaced = {}
            for _, connection in connections(signal) do
                if connection.LuaConnection and connection.Function and connection.Enabled then
                    table.insert(replaced, connection)
                end
            end
            for _, connection in replaced do
                connection.Disable()
            end
            local own = signal:Connect(function(...)
                for i, connection in replaced do
                    local fn = connection.Function
                    local info = { Connection = connection, Function = fn, Index = i - 1 }
                    if hook(info, ...) ~= false then
                        task.spawn(fn, ...)
                    end
                end
            end)
            table.insert(hooked, { signal = signal, own = own, replaced = replaced })
        end)
        g.restoresignal = newcclosure(restore)
        g.issignalhooked = newcclosure(function(signal)
            return find(signal) ~= nil
        end)
        g.hook_signal, g.restore_signal, g.is_signal_hooked = g.hooksignal, g.restoresignal, g.issignalhooked
    end
    if g.trampolinecall == nil then
        local threadof, clone, info, load = __rk_threadof, clonefunction, debug.info, loadstring
        local setidentity = setthreadidentity
        local function frame(entry)
            local source, name = info(entry.func, "sn")
            if not string.match(name, "^[%a_][%w_]*$") then
                name = "frame"
            end
            local padding = string.rep("\n", math.max((entry.currentline or 1) - 1, 0))
            local code = padding .. "local function " .. name .. "(f, ...) return f(...) end return " .. name
            return assert(load(code, "=" .. source))()
        end
        g.trampolinecall = newcclosure(function(target, stack, options, ...)
            if type(target) ~= "function" then
                error("invalid argument #1 to 'trampolinecall' (function expected)", 2)
            end
            options = options or {}
            if options.env then
                target = clone(target)
                setfenv(target, options.env)
            end
            local chain = { target, ... }
            local count = select("#", ...) + 1
            for _, entry in stack or {} do
                table.insert(chain, 1, frame(entry))
                count += 1
            end
            local entryPoint = chain[1]
            if options.identity then
                local first, identity = entryPoint, options.identity
                entryPoint = function(...)
                    setidentity(identity)
                    return first(...)
                end
            end
            local co = options.thread and threadof(options.thread, entryPoint) or coroutine.create(entryPoint)
            local results = table.pack(coroutine.resume(co, table.unpack(chain, 2, count)))
            if coroutine.status(co) == "suspended" then
                task.cancel(co)
                error("trampolinecall: the function cannot yield", 2)
            end
            return table.unpack(results, 1, results.n)
        end)
        g.trampoline_call = g.trampolinecall
    end
    if g.oth == nil then
        local hook, restore, create, resume = hookfunction, restorefunction, coroutine.create, coroutine.resume
        local running, status = coroutine.running, coroutine.status
        local hooks = setmetatable({}, { __mode = "k" })
        local function current(name)
            local entry = hooks[running()]
            if not entry then
                error(name .. ": not inside an oth hook", 3)
            end
            return entry
        end
        local oth = {}
        oth.hook = newcclosure(function(target, callback)
            if type(target) ~= "function" or not iscclosure(target) then
                error("invalid argument #1 to 'oth.hook' (C function expected)", 2)
            end
            if type(callback) ~= "function" then
                error("invalid argument #2 to 'oth.hook' (function expected)", 2)
            end
            return (hook(target, newcclosure(function(...)
                local co = create(callback)
                hooks[co] = { caller = running(), callback = callback }
                local results = table.pack(resume(co, ...))
                if status(co) == "suspended" then
                    task.cancel(co)
                    error("oth: the hook cannot yield", 2)
                end
                hooks[co] = nil
                if not results[1] then
                    error(results[2], 0)
                end
                return table.unpack(results, 2, results.n)
            end)))
        end)
        oth.unhook = newcclosure(function(target)
            restore(target)
        end)
        oth.is_hook_thread = newcclosure(function()
            return hooks[running()] ~= nil
        end)
        oth.get_original_thread = newcclosure(function()
            return current("get_original_thread").caller
        end)
        oth.get_root_callback = newcclosure(function()
            return current("get_root_callback").callback
        end)
        g.oth = table.freeze(oth)
    end
    local original_ok, original_error = pcall(function()
        if g.getoriginalenv ~= nil then
            return
        end
        if not __rk_original_env then
            local protect, unhooked, standin = __rk_protect, __rk_unhooked, __rk_standin
            local clone, freeze, rawmeta = clonefunction, table.freeze, getrawmetatable
            local kind, typeOf, raise, pack, unpack = type, typeof, error, table.pack, table.unpack
            local function keep(fn)
                local ok, copy = pcall(clone, unhooked(fn))
                if not ok then
                    return nil
                end
                protect(copy)
                return copy
            end
            local env = {}
            local function add(name, value)
                if kind(value) == "function" then
                    env[name] = keep(value)
                elseif kind(value) == "table" then
                    local copy = {}
                    for key, item in value do
                        copy[key] = if kind(item) == "function" then keep(item) else item
                    end
                    env[name] = freeze(copy)
                else
                    env[name] = value
                end
            end
            for _, name in {
                "assert", "error", "getfenv", "getmetatable", "ipairs", "next", "newproxy", "pairs", "pcall",
                "print", "rawequal", "rawget", "rawlen", "rawset", "require", "select", "setfenv",
                "setmetatable", "tonumber", "tostring", "type", "typeof", "unpack", "warn", "xpcall",
                "time", "tick", "wait", "spawn", "delay", "bit32", "buffer", "coroutine", "debug", "math",
                "os", "string", "table", "task", "utf8", "vector", "game", "workspace", "script", "Instance",
                "Enum", "Vector2", "Vector3", "CFrame", "Color3", "UDim", "UDim2", "Random", "DateTime",
            } do
                add(name, getfenv()[name])
            end
            for name, value in next, getgenv() do
                if kind(value) == "function" and string.sub(name, 1, 5) ~= "__rk_" and env[name] == nil then
                    add(name, value)
                end
            end

            local index = keep(rawmeta(game).__index)
            local wrap
            local function wrapInstance(object)
                return standin({
                    __type = "Instance",
                    __index = function(_, key)
                        local value = index(object, key)
                        if kind(value) == "function" then
                            local method = unhooked(value)
                            return function(_, ...)
                                return method(object, ...)
                            end
                        end
                        return if typeOf(value) == "Instance" then wrapInstance(value) else value
                    end,
                    __newindex = function(_, key, value)
                        object[key] = value
                    end,
                    __tostring = function()
                        return index(object, "Name")
                    end,
                    __metatable = "The metatable is locked",
                })
            end
            function wrap(object)
                if typeOf(object) == "Instance" then
                    return wrapInstance(object)
                end
                if kind(object) ~= "table" then
                    raise("invalid argument #1 to 'getoriginalenv' (object or table expected)", 3)
                end
                local metatable = {}
                for name, value in next, rawmeta(object) or {} do
                    metatable[name] = if kind(value) == "function"
                        then (function(original)
                            return function(_, ...)
                                return original(object, ...)
                            end
                        end)(unhooked(value))
                        else value
                end
                if kind(metatable.__index) ~= "function" then
                    local fallback = metatable.__index
                    metatable.__index = function(_, key)
                        local value = rawget(object, key)
                        if value == nil and fallback then
                            return fallback[key]
                        end
                        return value
                    end
                end
                return setmetatable({}, metatable)
            end
            freeze(env)
            local get = newcclosure(function(...)
                if select("#", ...) == 0 or (...) == nil then
                    return env
                end
                return wrap((...))
            end)
            protect(get)
            __rk_original_env = get
        end
        local globals = getrawmetatable(g)
        setreadonly(globals, false)
        local below, original = globals.__index, __rk_original_env
        rawset(below, "getoriginalenv", original)
        globals.__newindex = function(t, key, value)
            if key == "getoriginalenv" or key == "get_original_env" then
                error("getoriginalenv cannot be replaced", 2)
            end
            rawset(t, key, value)
        end
        rawset(below, "get_original_env", original)
    end)
    if not original_ok then
        warn("getoriginalenv: " .. tostring(original_error))
    end
    if g.raknet == nil then
        local listen, poll, send = __rk_raknet_listen, __rk_raknet_poll, __rk_raknet_send
        local outgoing, incoming = {}, {}
        local running = false
        local function pump()
            while #outgoing > 0 or #incoming > 0 do
                while true do
                    local direction, data = poll()
                    if not direction then
                        break
                    end
                    local packet = table.freeze({
                        PacketId = string.byte(data, 1) or 0,
                        Size = #data,
                        AsString = data,
                        AsBuffer = buffer.fromstring(data),
                        Block = function()
                            error("raknet: blocking packets is not supported", 2)
                        end,
                    })
                    for _, hook in table.clone(direction == 1 and incoming or outgoing) do
                        task.spawn(hook, packet)
                    end
                end
                task.wait()
            end
            running = false
            listen(false)
        end
        local function add(hooks)
            return newcclosure(function(hook)
                if type(hook) ~= "function" then
                    error("raknet: function expected", 2)
                end
                listen(true)
                table.insert(hooks, hook)
                if not running then
                    running = true
                    task.spawn(pump)
                end
            end)
        end
        local function remove(hooks)
            return newcclosure(function(hook)
                local at = table.find(hooks, hook)
                if at then
                    table.remove(hooks, at)
                end
            end)
        end
        local function transmit(received)
            return newcclosure(function(data)
                if type(data) == "buffer" then
                    data = buffer.tostring(data)
                elseif type(data) == "table" then
                    data = string.char(table.unpack(data))
                end
                send(data, received)
            end)
        end
        g.raknet = table.freeze({
            addsendhook = add(outgoing),
            removesendhook = remove(outgoing),
            addreceivehook = add(incoming),
            removereceivehook = remove(incoming),
            send = transmit(false),
            receive = transmit(true),
        })
    end
    if g.messagebox == nil then
        local block, start, poll = __rk_messagebox, __rk_dialog_start, __rk_dialog_poll
        g.messagebox = newcclosure(function(text, caption, flags)
            if type(text) ~= "string" then
                error("invalid argument #1 to 'messagebox' (string expected)", 2)
            end
            caption = type(caption) == "string" and caption or "Rakione"
            flags = type(flags) == "number" and flags or 0
            if not coroutine.isyieldable() then
                return block(text, caption, flags)
            end
            local id = start("message", caption, text, "", flags)
            while not id do
                task.wait(0.1)
                id = start("message", caption, text, "", flags)
            end
            while true do
                local done, button = poll(id)
                if done then
                    return button
                end
                task.wait()
            end
        end)
    end
    if g.http == nil then
        g.http = { request = g.request }
    end
    if g.websocket == nil then
        g.websocket = g.WebSocket
    end
    if g.Signal == nil then
        local function new()
            local connections, waiting = {}, {}
            local signal = {}
            function signal:Connect(callback)
                if type(callback) ~= "function" then
                    error("invalid argument #1 to 'Connect' (function expected)", 2)
                end
                local connection = { Connected = true }
                function connection:Disconnect()
                    self.Connected = false
                    local i = table.find(connections, self)
                    if i then
                        table.remove(connections, i)
                    end
                end
                connection.callback = callback
                table.insert(connections, connection)
                return connection
            end
            function signal:Once(callback)
                if type(callback) ~= "function" then
                    error("invalid argument #1 to 'Once' (function expected)", 2)
                end
                local connection
                connection = signal:Connect(function(...)
                    connection:Disconnect()
                    callback(...)
                end)
                return connection
            end
            function signal:Wait()
                table.insert(waiting, coroutine.running())
                return coroutine.yield()
            end
            function signal:Fire(...)
                local resume, call = waiting, table.clone(connections)
                waiting = {}
                for _, thread in resume do
                    if coroutine.status(thread) == "suspended" then
                        task.spawn(thread, ...)
                    end
                end
                for _, connection in call do
                    if connection.Connected then
                        task.spawn(connection.callback, ...)
                    end
                end
            end
            return signal
        end
        g.Signal = { new = new }
    end
    if g.queueonteleport then
        return
    end

    local queue, clear, leaving = __rk_queueonteleport, __rk_clearteleportqueue, __rk_teleporting
    local watching = false
    g.queueonteleport = newcclosure(function(source)
        if not watching then
            watching = true
            game:GetService("Players").LocalPlayer.OnTeleport:Connect(function(state)
                if state == Enum.TeleportState.InProgress then
                    leaving(game:GetDebugId())
                end
            end)
        end
        queue(source)
    end)
    g.queue_on_teleport = g.queueonteleport
    g.clearqueueonteleport = newcclosure(function()
        clear()
    end)
    g.clearteleportqueue = g.clearqueueonteleport
    g.clear_teleport_queue = g.clearqueueonteleport

    local bump, restore = __rk_idbump, __rk_idrestore
    local function elevated(fn)
        local old = { pcall(bump) }
        local ok, result = pcall(function()
            return fn(UserSettings():GetService("UserGameSettings"))
        end)
        if old[1] then
            pcall(restore, table.unpack(old, 2))
        end
        if not ok then
            error(result, 3)
        end
        return result
    end
    local UNCAPPED = 9999
    local pace = __rk_setframecap
    g.setfpscap = newcclosure(function(cap)
        if type(cap) ~= "number" or cap ~= cap then
            error("invalid argument #1 to 'setfpscap' (number expected)", 2)
        end
        pace(math.max(math.floor(cap), 0))
        elevated(function(settings)
            settings.FramerateCap = cap <= 0 and UNCAPPED or math.min(math.floor(cap), UNCAPPED)
        end)
    end)
    g.getfpscap = newcclosure(function()
        local cap = elevated(function(settings)
            return settings.FramerateCap
        end)
        return cap >= UNCAPPED and 0 or cap
    end)
end)
