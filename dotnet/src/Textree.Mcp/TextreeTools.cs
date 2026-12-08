using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.Extensions.DependencyInjection;
using ModelContextProtocol.Protocol;
using ModelContextProtocol.Server;

namespace Textree.Mcp;

/// <summary>Adds the Textree tools to an MCP server.</summary>
public static class TextreeTools
{
    /// <summary>What an agent should know about the tools as a whole. Put it in the instructions of your server.</summary>
    public const string Instructions = Tools.Instructions;

    /// <summary>
    /// Adds the Textree tools. Other tools of the server, its transport, and who may call it stay as they are.
    /// </summary>
    /// <exception cref="ArgumentException">There is no <see cref="TextreeToolsOptions.Open"/>, or an added argument has
    /// the name of one a tool has already.</exception>
    public static IMcpServerBuilder WithTextreeTools(this IMcpServerBuilder builder, Action<TextreeToolsOptions> configure)
    {
        var options = new TextreeToolsOptions();
        configure(options);
        return builder.WithTools(Create(options));
    }

    private static List<McpServerTool> Create(TextreeToolsOptions options)
    {
        var open = options.Open ?? throw new ArgumentException($"{nameof(TextreeToolsOptions)}.{nameof(options.Open)} is not set: the tools have no documents to work on.");
        var (plans, ingester) = (options.Plans, options.Ingester);
        var tools = Of<Tools>(tree => new Tools(tree, new Plans(plans, tree.Key)));
        if (ingester is not null)
        {
            tools = tools.Concat(Of<IngestTool>(tree => new IngestTool(ingester(tree), new Plans(plans, tree.Key))));
        }
        return [.. tools.Select(tool =>
        {
            foreach (var argument in options.Arguments)
            {
                Add(argument, tool.ProtocolTool);
            }
            return new OnDocuments(tool, open);
        })];
    }

    /// <summary>The tools of a class. An instance is made for each call, from the documents of that call.</summary>
    private static IEnumerable<McpServerTool> Of<T>(Func<DocumentTree, object> target) =>
        typeof(T).GetMethods(BindingFlags.Public | BindingFlags.Instance | BindingFlags.DeclaredOnly)
            .Where(m => m.GetCustomAttribute<McpServerToolAttribute>() is not null)
            .Select(m => McpServerTool.Create(m, request => target((DocumentTree)request.Items[OnDocuments.Item]!)));

    private static void Add(ToolArgument argument, Tool tool)
    {
        var schema = JsonObject.Create(tool.InputSchema)!;
        if (schema["properties"] is not JsonObject properties)
        {
            schema["properties"] = properties = [];
        }
        if (!properties.TryAdd(argument.Name, argument.Schema.DeepClone()))
        {
            throw new ArgumentException($"The tool {tool.Name} has an argument {argument.Name} already.");
        }
        if (argument.Required)
        {
            if (schema["required"] is not JsonArray required)
            {
                schema["required"] = required = [];
            }
            required.Add(argument.Name);
        }
        tool.InputSchema = JsonSerializer.SerializeToElement(schema);
    }

    /// <summary>A tool that checks the arguments of a call and then works on the documents the host gives for it.</summary>
    private sealed class OnDocuments(
        McpServerTool tool, Func<RequestContext<CallToolRequestParams>, CancellationToken, ValueTask<DocumentTree>> open) : DelegatingMcpServerTool(tool)
    {
        public const string Item = "Textree.Mcp.DocumentTree";

        public override async ValueTask<CallToolResult> InvokeAsync(RequestContext<CallToolRequestParams> request, CancellationToken cancellationToken = default)
        {
            if (Arguments.Problem(ProtocolTool, request.Params?.Arguments) is { } problem)
            {
                return new CallToolResult { IsError = true, Content = [new TextContentBlock { Text = problem + "\n" }] };
            }
            request.Items[Item] = await open(request, cancellationToken)
                ?? throw new InvalidOperationException($"{nameof(TextreeToolsOptions)}.{nameof(TextreeToolsOptions.Open)} gave no documents.");
            return await base.InvokeAsync(request, cancellationToken);
        }
    }
}
