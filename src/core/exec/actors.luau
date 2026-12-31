-- SPDX-License-Identifier: AGPL-3.0-or-later
local installed, install_error = pcall(function()
    local g = getgenv()
    if g.__rk_actor_api then
        return
    end
    local folder_name = "__RakioneActorChannels"
    local function channel_folder()
        local workspace = game:GetService("Workspace")
        local folder = workspace:FindFirstChild(folder_name)
        if not folder then
            folder = Instance.new("Folder")
            folder.Name = folder_name
            folder.Parent = workspace
        end
        return folder
    end

    local function make_signal()
        local handlers = {}
        local waiting = {}
        local signal
        signal = {
            Connect = function(_, callback)
                local connection = { Connected = true }
                connection.Disconnect = function(self)
                    handlers[self] = nil
                end
                handlers[connection] = callback
                return connection
            end,
            Once = function(_, callback)
                local connection
                connection = signal:Connect(function(...)
                    connection:Disconnect()
                    callback(...)
                end)
                return connection
            end,
            Wait = function()
                local thread = coroutine.running()
                waiting[#waiting + 1] = thread
                return coroutine.yield()
            end,
            Fire = function(_, ...)
                local args = table.pack(...)
                local waiters = waiting
                waiting = {}
                for _, thread in ipairs(waiters) do
                    task.spawn(function()
                        coroutine.resume(thread, table.unpack(args, 1, args.n))
                    end)
                end
                for connection, callback in next, handlers do
                    task.spawn(function()
                        callback(table.unpack(args, 1, args.n))
                    end)
                end
            end,
        }
        return signal
    end

    local function event_object(event)
        g.__rk_channel_event_objects = g.__rk_channel_event_objects or {}
        local objects = g.__rk_channel_event_objects
        local key = event.Name
        if objects[key] then
            return objects[key]
        end
        local signal = make_signal()
        local object = { Event = signal, Instance = event }
        local vm = game:GetService("HttpService"):GenerateGUID(false)
        event.Event:Connect(function(from, ...)
            if from ~= vm then
                signal:Fire(...)
            end
        end)
        object.Connect = function(self, callback)
            if type(callback) ~= "function" then
                error("EventObject: callback function expected", 2)
            end
            return signal:Connect(callback)
        end
        object.Once = function(self, callback)
            if type(callback) ~= "function" then
                error("EventObject: callback function expected", 2)
            end
            return signal:Once(callback)
        end
        object.Wait = function(self)
            return signal:Wait()
        end
        object.Fire = function(self, ...)
            signal:Fire(...)
            event:Fire(vm, ...)
        end
        object.Destroy = function(self)
            signal.Fire = function() end
            signal.Connect = function()
                error("EventObject destroyed", 2)
            end
            event:Destroy()
            objects[key] = nil
        end
        objects[key] = object
        return object
    end

    if g.getactors == nil then
        g.getactors = function()
            local out, seen = {}, {}
            for _, value in ipairs(g.getinstances()) do
                if typeof(value) == "Instance" and value:IsA("Actor") and not seen[value] then
                    seen[value] = true
                    out[#out + 1] = value
                end
            end
            return out
        end
    end

    if g.isparallel == nil then
        g.isparallel = newcclosure(__rk_isparallel)
        g.is_parallel, g.checkparallel = g.isparallel, g.isparallel
    end

    if g.run_on_actor == nil then
        g.run_on_actor = newcclosure(__rk_runonactor)
        g.runonactor = g.run_on_actor
        g.getactorthreads = newcclosure(__rk_getactorthreads)
        g.get_actor_threads = g.getactorthreads
        g.getactorfromthread = newcclosure(__rk_getactorfromthread)
        g.get_actor_from_thread = g.getactorfromthread
        g.runonthread = newcclosure(__rk_runonthread)
        g.run_on_thread = g.runonthread
    end

    if g.create_comm_channel == nil then
        g.create_comm_channel = function()
            local folder = channel_folder()
            local id = (folder:GetAttribute("__rk_next_channel") or 0) + 1
            folder:SetAttribute("__rk_next_channel", id)
            local event = Instance.new("BindableEvent")
            event.Name = "channel_" .. tostring(id)
            event.Parent = folder
            return id, event_object(event)
        end
    end

    if g.get_comm_channel == nil then
        g.get_comm_channel = function(id)
            if type(id) ~= "number" or id < 1 or id % 1 ~= 0 then
                return nil
            end
            local folder = channel_folder()
            local event = folder:FindFirstChild("channel_" .. tostring(id))
            if event and event:IsA("BindableEvent") then
                return event_object(event)
            end
            return nil
        end
    end
end)
if installed then
    local g = getgenv()
    g.__rk_actor_api = true
else
    pcall(function() warn("Rakione actor API install failed: " .. tostring(install_error)) end)
end
